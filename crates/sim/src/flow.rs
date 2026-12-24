//! How townspeople find their way: for each place somebody walks to, the
//! distance of every tile around it, grown outward only as far as it is asked
//! for. A finished distance is the true shortest one, so an answer depends on
//! the ground and the buildings alone, never on who asked first. That is why
//! none of this is state.

use crate::map::{GameMap, Tile};
use crate::math::{Fx, V2, dist2, step_toward};
use crate::pathfinding::clear_straight_line;
use crate::terrain::Domain;
use fixed_map::Map as KeyMap;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Cost of one plain tile.
pub const TILE: u32 = 200;
/// Paved ground: three tenths faster than grass, whatever it runs over.
const PAVED: u32 = 154;
const DITCH: u32 = 800;
const RUBBLE: u32 = 600;
/// Nobody walks further than this for his work.
const LIMIT: u32 = 260 * TILE;
/// Tiles anybody will go round something, beyond four times the straight way.
const DETOUR: u32 = 60;
/// At most this many tiles to work from, and it is a spot and not a building.
const SPOT: usize = 5;
const PAGE: i32 = 16;
const PAGE_TILES: usize = (PAGE * PAGE) as usize;
const FAR: u32 = u32::MAX;
/// Tiles ahead a walker looks for a straight line.
const SIGHT: usize = 4;
const STEPS: [(i32, i32); 8] = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];

/// What stands on a tile, as a walker cares about it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Piece {
    #[default]
    Open,
    Road,
    Solid,
    Ditch,
    Rubble,
    Gate { team: u8, open: bool },
}

/// Whom the way is for, where it leads, and whether it is walked or measured
/// as the reach of a service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Aim {
    pub team: u8,
    pub place: u64,
    pub service: bool,
}

#[derive(Default)]
struct Field {
    goals: Vec<Tile>,
    /// Index into `pages`, plus one.
    table: Vec<u16>,
    pages: Vec<[u32; PAGE_TILES]>,
    used: usize,
    /// Searched toward here first. It changes how much is searched and never
    /// what is found.
    focus: Option<Tile>,
    /// By cost so far and the least that can remain to the focus.
    front: BinaryHeap<Reverse<(u32, u32)>>,
    asked: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    There,
    Step(V2),
    /// No way leads there.
    Lost,
}

#[derive(Default)]
pub struct Flow {
    digest: u64,
    size: i32,
    /// Cost of the bare ground, zero where nobody walks.
    ground: Vec<u32>,
    /// Bit 8: looked at. Bits 0 to 7: which neighbours can be stepped to.
    links: Vec<u16>,
    pieces: Vec<Piece>,
    built: Vec<(u32, Piece)>,
    fields: KeyMap<Aim, Field>,
    spare: Vec<Field>,
    now: u64,
}

fn passes(piece: Piece, team: u8) -> bool {
    match piece {
        Piece::Solid => false,
        Piece::Gate { team: his, open } => open || his == team,
        _ => true,
    }
}

impl Flow {
    /// Start over if this is other ground than last time.
    pub fn tread(&mut self, map: &GameMap, now: u64) {
        self.now = now;
        if self.digest == map.digest() && self.size == map.size() {
            return;
        }
        let size = map.size();
        let n = (size * size) as usize;
        *self = Flow { digest: map.digest(), size, now, ..Flow::default() };
        self.ground = (0..n as i32)
            .map(|i| {
                let t = Tile::new(i % size, i / size);
                if !map.point_clear(Domain::Land, t.centre()) {
                    0
                } else if map.tile(t).road {
                    PAVED
                } else {
                    (map.move_cost(Domain::Land, t) * i64::from(TILE)).to_num()
                }
            })
            .collect();
        self.links = vec![0; n];
        self.pieces = vec![Piece::Open; n];
    }

    fn index(&self, t: Tile) -> Option<usize> {
        (t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size).then(|| (t.ty * self.size + t.tx) as usize)
    }

    /// Take over what now stands, one entry a tile, and mend the known ways.
    pub fn rebuild(&mut self, map: &GameMap, all: impl Iterator<Item = (Tile, Piece)>) {
        let mut built: Vec<(u32, Piece)> = all
            .filter(|(_, p)| *p != Piece::Open)
            .filter_map(|(t, p)| Some((self.index(t)? as u32, p)))
            .collect();
        built.sort_unstable_by_key(|b| b.0);
        built.dedup_by_key(|b| b.0);
        let mut changed: Vec<u32> = Vec::new();
        for &(i, p) in &built {
            if self.pieces[i as usize] != p {
                changed.push(i);
            }
        }
        for &(i, _) in &self.built {
            if built.binary_search_by_key(&i, |b| b.0).is_err() {
                changed.push(i);
                self.pieces[i as usize] = Piece::Open;
            }
        }
        for &(i, p) in &built {
            self.pieces[i as usize] = p;
        }
        self.built = built;
        if changed.is_empty() {
            return;
        }
        let near: Vec<Tile> = {
            let size = self.size;
            let mut all: Vec<Tile> = changed
                .iter()
                .map(|&i| Tile::new(i as i32 % size, i as i32 / size))
                .flat_map(|t| (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| t.step(dx, dy))))
                .filter(|&t| self.index(t).is_some())
                .collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        let mut fields = std::mem::take(&mut self.fields);
        fields.retain(|&aim, f| {
            let moved = f.goals.iter().any(|&g| changed.iter().any(|&i| self.index(g) == Some(i as usize)));
            let keep = !moved && f.asked + 400 >= self.now;
            if keep {
                self.repair(map, aim, f, &near);
            } else {
                self.spare.push(std::mem::take(f));
            }
            keep
        });
        self.fields = fields;
    }

    /// Mend a field after the tiles amid `near` changed. Whatever no longer has
    /// a neighbour to account for its cost is forgotten, nearest first, and the
    /// search takes up again around the hole; the rest is as good as new.
    fn repair(&mut self, map: &GameMap, aim: Aim, f: &mut Field, near: &[Tile]) {
        let mut doubt: BinaryHeap<Reverse<(u32, u32)>> = near
            .iter()
            .map(|&t| (f.at(self.size, t), self.index(t).expect("on the map") as u32))
            .filter(|d| d.0 != FAR)
            .map(Reverse)
            .collect();
        for &Reverse((d, i)) in &doubt {
            f.open(self.size, d, i);
        }
        while let Some(Reverse((d, i))) = doubt.pop() {
            let t = Tile::new(i as i32 % self.size, i as i32 / self.size);
            if d == 0 || f.at(self.size, t) != d {
                continue;
            }
            let held = STEPS.iter().enumerate().any(|(n, &(dx, dy))| {
                let from = f.at(self.size, t.step(dx, dy));
                from < d && self.step_cost(map, aim, i as usize, n).is_some_and(|(_, c)| from + c == d)
            });
            if held {
                continue;
            }
            f.put(self.size, t, FAR);
            for (dx, dy) in STEPS {
                let by = t.step(dx, dy);
                let their = f.at(self.size, by);
                if their != FAR && let Some(j) = self.index(by) {
                    f.open(self.size, their, j as u32);
                    if their > d {
                        doubt.push(Reverse((their, j as u32)));
                    }
                }
            }
        }
    }

    fn cost(&self, i: usize, team: u8, service: bool) -> Option<u32> {
        let ground = self.ground[i];
        let piece = self.pieces[i];
        if ground == 0 || !passes(piece, team) {
            return None;
        }
        Some(match piece {
            Piece::Road if service => TILE * 3 / 5,
            Piece::Road => PAVED,
            Piece::Ditch => DITCH,
            Piece::Rubble => RUBBLE,
            _ => ground,
        })
    }

    pub fn walkable(&self, team: u8, t: Tile) -> bool {
        self.index(t).is_some_and(|i| self.cost(i, team, false).is_some())
    }

    /// Which neighbours the bare ground lets a walker step to: a curved bank may
    /// run between two dry centres.
    fn links(&mut self, map: &GameMap, i: usize) -> u16 {
        if self.links[i] == 0 {
            let t = Tile::new(i as i32 % self.size, i as i32 / self.size);
            let mut mask = 256;
            for (n, (dx, dy)) in STEPS.into_iter().enumerate() {
                let to = t.step(dx, dy);
                if self.index(to).is_some_and(|j| self.ground[j] > 0)
                    && map.segment_clear(Domain::Land, t.centre(), to.centre())
                {
                    mask |= 1 << n;
                }
            }
            self.links[i] = mask;
        }
        self.links[i]
    }

    /// Cost of one step, if it can be made.
    fn step_cost(&mut self, map: &GameMap, aim: Aim, i: usize, n: usize) -> Option<(usize, u32)> {
        if self.links(map, i) & (1 << n) == 0 {
            return None;
        }
        let (dx, dy) = STEPS[n];
        let j = (i as i32 + dy * self.size + dx) as usize;
        let both = self.cost(i, aim.team, aim.service)? + self.cost(j, aim.team, aim.service)?;
        if n < 4 {
            return Some((j, both / 2));
        }
        // Not between two corners.
        self.cost((i as i32 + dx) as usize, aim.team, aim.service)?;
        self.cost((i as i32 + dy * self.size) as usize, aim.team, aim.service)?;
        Some((j, both * 181 / 256))
    }

    /// Make sure a way to `aim` is known; `goals` names the tiles it ends on.
    fn field(&mut self, aim: Aim, goals: impl FnOnce(&mut Vec<Tile>), from: Tile) {
        if self.fields.contains_key(&aim) {
            return;
        }
        let mut f = self.spare.pop().unwrap_or_default();
        let side = (self.size + PAGE - 1) / PAGE;
        f.goals.clear();
        f.front.clear();
        f.used = 0;
        f.table.clear();
        f.table.resize((side * side) as usize, 0);
        goals(&mut f.goals);
        // One tree or rock is visited from one side; a building from all.
        f.focus = (f.goals.len() <= SPOT && !aim.service).then_some(from);
        for n in 0..f.goals.len() {
            let t = f.goals[n];
            if let Some(i) = self.index(t)
                && self.cost(i, aim.team, aim.service).is_some()
            {
                f.put(self.size, t, 0);
                f.open(self.size, 0, i as u32);
            }
        }
        self.fields.insert(aim, f);
    }

    /// Cost of the way from `from`, or nothing when there is none.
    pub fn cost_from(
        &mut self,
        map: &GameMap,
        aim: Aim,
        goals: impl FnOnce(&mut Vec<Tile>),
        from: Tile,
    ) -> Option<u32> {
        // Nobody stands there, and asking would search the whole map to say so.
        self.cost(self.index(from)?, aim.team, aim.service)?;
        self.field(aim, goals, from);
        let mut f = std::mem::take(self.fields.get_mut(&aim)?);
        f.asked = self.now;
        let crow = f.goals.iter().map(|g| (g.tx - from.tx).abs().max((g.ty - from.ty).abs())).min().unwrap_or(0);
        let limit = ((crow as u32 * 4 + DETOUR) * TILE).min(LIMIT);
        let left = f.left(from);
        while let Some(&Reverse((sum, i))) = f.front.peek() {
            // Past every tie as well, so that all the ways of equal length are
            // known and the choice between them is always the same.
            if f.at(self.size, from).saturating_add(left) < sum || sum > limit + left {
                break;
            }
            f.front.pop();
            let t = Tile::new(i as i32 % self.size, i as i32 / self.size);
            let d = sum - f.left(t);
            if d != f.at(self.size, t) {
                continue;
            }
            for (n, (dx, dy)) in STEPS.into_iter().enumerate() {
                let Some((j, c)) = self.step_cost(map, aim, i as usize, n) else { continue };
                let to = t.step(dx, dy);
                if d + c < f.at(self.size, to) {
                    f.put(self.size, to, d + c);
                    f.open(self.size, d + c, j as u32);
                }
            }
        }
        let d = f.at(self.size, from);
        *self.fields.get_mut(&aim)? = f;
        (d <= limit).then_some(d)
    }

    /// The next tile of a shortest way from `t`, whose cost is known to be `d`.
    fn next(&mut self, map: &GameMap, aim: Aim, t: Tile, d: u32) -> Option<(Tile, u32)> {
        let i = self.index(t)?;
        (0..STEPS.len()).find_map(|n| {
            let (_, c) = self.step_cost(map, aim, i, n)?;
            let to = t.step(STEPS[n].0, STEPS[n].1);
            let there = self.fields.get(&aim)?.at(self.size, to);
            (there != FAR && there + c == d).then_some((to, there))
        })
    }

    /// One stride of `reach` plain tiles along the way. `lane` keeps two people
    /// on one street from walking inside each other.
    pub fn walk(
        &mut self,
        map: &GameMap,
        aim: Aim,
        goals: impl FnOnce(&mut Vec<Tile>),
        pos: V2,
        lane: V2,
        reach: Fx,
    ) -> Walk {
        let here = Tile::under(pos);
        if !self.walkable(aim.team, here) {
            return self.step_out(map, aim.team, pos, reach);
        }
        let Some(mut d) = self.cost_from(map, aim, goals, here) else { return Walk::Lost };
        if d == 0 {
            return Walk::There;
        }
        let i = self.index(here).expect("walkable");
        let pace = self.cost(i, aim.team, false).unwrap_or(TILE);
        let reach = reach * i64::from(TILE) / i64::from(pace);
        let mut ahead = [here; SIGHT];
        let mut seen = 0;
        let mut t = here;
        while seen < SIGHT {
            let Some((to, left)) = self.next(map, aim, t, d) else { break };
            ahead[seen] = to;
            (t, d) = (to, left);
            seen += 1;
        }
        let clear = |a: V2, b: V2| {
            clear_straight_line(&|x, y| self.walkable(aim.team, Tile::new(x, y)), a, b)
                && map.segment_clear(Domain::Land, a, b)
        };
        for t in ahead[..seen].iter().rev() {
            for goal in [t.centre().add(lane), t.centre()] {
                if clear(pos, goal) {
                    return Walk::Step(step_toward(pos, goal, reach, crate::fx!("0.001")).pos);
                }
            }
        }
        // He strayed off the middle of his tile; from there the next is in reach.
        let back = step_toward(pos, here.centre(), reach, crate::fx!("0.001")).pos;
        Walk::Step(if map.point_clear(Domain::Land, back) { back } else { here.centre() })
    }

    /// Something was built where he stands: leave by the nearest open tile.
    pub fn step_out(&self, map: &GameMap, team: u8, pos: V2, reach: Fx) -> Walk {
        let home = Tile::under(pos);
        let out = (-5..=5)
            .flat_map(|dy| (-5..=5).map(move |dx| home.step(dx, dy)))
            .filter(|&t| self.walkable(team, t))
            .min_by_key(|t| (dist2(t.centre(), pos), *t));
        let Some(out) = out else { return Walk::Lost };
        let to = step_toward(pos, out.centre(), reach, crate::fx!("0.001")).pos;
        Walk::Step(if map.point_clear(Domain::Land, to) { to } else { out.centre() })
    }
}

impl Field {
    fn slot(&self, size: i32, t: Tile) -> Option<(usize, usize)> {
        if t.tx < 0 || t.ty < 0 || t.tx >= size || t.ty >= size {
            return None;
        }
        let side = (size + PAGE - 1) / PAGE;
        let page = (t.ty / PAGE * side + t.tx / PAGE) as usize;
        Some((page, (t.ty % PAGE * PAGE + t.tx % PAGE) as usize))
    }

    /// The least it can cost from `t` to the focus, on pavement all the way.
    fn left(&self, t: Tile) -> u32 {
        let Some(to) = self.focus else { return 0 };
        let (dx, dy) = ((t.tx - to.tx).unsigned_abs(), (t.ty - to.ty).unsigned_abs());
        let slant = dx.min(dy);
        (dx.max(dy) - slant) * PAVED + slant * (2 * PAVED * 181 / 256)
    }

    fn open(&mut self, size: i32, d: u32, i: u32) {
        let t = Tile::new(i as i32 % size, i as i32 / size);
        self.front.push(Reverse((d + self.left(t), i)));
    }

    fn at(&self, size: i32, t: Tile) -> u32 {
        let Some((page, tile)) = self.slot(size, t) else { return FAR };
        match self.table.get(page) {
            Some(&n) if n > 0 => self.pages[usize::from(n) - 1][tile],
            _ => FAR,
        }
    }

    fn put(&mut self, size: i32, t: Tile, d: u32) {
        let Some((page, tile)) = self.slot(size, t) else { return };
        if self.table[page] == 0 {
            if self.used == self.pages.len() {
                self.pages.push([FAR; PAGE_TILES]);
            } else {
                self.pages[self.used] = [FAR; PAGE_TILES];
            }
            self.used += 1;
            self.table[page] = self.used as u16;
        }
        self.pages[usize::from(self.table[page]) - 1][tile] = d;
    }
}

/// `std`'s map draws a random seed for its hasher. Nothing here depends on the
/// order of the map, and a fixed hasher is faster besides.
mod fixed_map {
    use crate::math::Fnv1a;
    use std::hash::{BuildHasherDefault, Hasher};

    #[derive(Default)]
    pub struct Fixed(Fnv1a);

    impl Hasher for Fixed {
        fn finish(&self) -> u64 {
            self.0.0
        }
        fn write(&mut self, bytes: &[u8]) {
            bytes.iter().for_each(|&b| self.write_u64(u64::from(b)));
        }
        fn write_u8(&mut self, v: u8) {
            self.write_u64(u64::from(v));
        }
        fn write_u64(&mut self, v: u64) {
            self.0.0 = (self.0.0 ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
        }
    }

    pub type Map<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<Fixed>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Aim = Aim { team: 0, place: 1, service: false };

    fn at(x: i32, y: i32) -> impl FnOnce(&mut Vec<Tile>) {
        move |g| g.push(Tile::new(x, y))
    }

    fn arrives(f: &mut Flow, map: &GameMap, from: Tile, x: i32, y: i32) -> Option<u32> {
        let mut pos = from.centre();
        for n in 0..4000 {
            match f.walk(map, HOME, at(x, y), pos, V2::new(crate::fx!("0.2"), crate::fx!("-0.2")), crate::fx!("0.44")) {
                Walk::There => return Some(n),
                Walk::Lost => return None,
                Walk::Step(p) => {
                    assert!(map.point_clear(Domain::Land, p));
                    pos = p;
                }
            }
        }
        panic!("still walking from {from:?} at {pos:?}");
    }

    fn maze() -> GameMap {
        GameMap::from_ascii("..........\n.####.###.\n.#..#.#...\n.#.##.#.##\n.#....#...\n.######.#.\n........#.\n~~~~~~.##.\n......~...\n..........")
    }

    #[test]
    fn everybody_arrives_from_everywhere_a_way_exists() {
        let map = maze();
        let mut f = Flow::default();
        f.tread(&map, 0);
        for y in 0..10 {
            for x in 0..10 {
                let t = Tile::new(x, y);
                if map.passable(Domain::Land, t) {
                    let way = map.connected(Domain::Land, t.centre(), Tile::new(9, 9).centre());
                    assert_eq!(arrives(&mut f, &map, t, 9, 9).is_some(), way, "{t:?}");
                }
            }
        }
    }

    #[test]
    fn the_answer_does_not_depend_on_who_asked_first() {
        let map = maze();
        let tiles: Vec<Tile> = (0..100).map(|i| Tile::new(i % 10, i / 10)).collect();
        let ask = |order: &[Tile]| {
            let mut f = Flow::default();
            f.tread(&map, 0);
            let mut out: Vec<_> = order.iter().map(|&t| (t, f.cost_from(&map, HOME, at(2, 2), t))).collect();
            out.sort_unstable();
            out
        };
        let mut back = tiles.clone();
        back.reverse();
        assert_eq!(ask(&tiles), ask(&back));
    }

    #[test]
    fn a_new_wall_is_walked_around_and_a_road_is_preferred() {
        let map = GameMap::from_ascii(&"............\n".repeat(12));
        let mut f = Flow::default();
        f.tread(&map, 0);
        let start = Tile::new(1, 6);
        let straight = f.cost_from(&map, HOME, at(10, 6), start).unwrap();
        assert_eq!(straight, 9 * TILE);
        f.rebuild(&map, (0..11).map(|y| (Tile::new(5, y), Piece::Solid)));
        let around = f.cost_from(&map, HOME, at(10, 6), start).unwrap();
        assert!(around > straight + 4 * TILE);
        f.rebuild(&map, (0..12).map(|y| (Tile::new(5, y), Piece::Gate { team: 1, open: false })));
        assert_eq!(f.cost_from(&map, HOME, at(10, 6), start), None, "through an enemy's gate");
        assert_eq!(arrives(&mut f, &map, start, 10, 6), None);
        f.rebuild(&map, (1..11).map(|x| (Tile::new(x, 6), Piece::Road)));
        let paved = f.cost_from(&map, HOME, at(10, 6), start).unwrap();
        assert_eq!(paved, 9 * PAVED);
        // Built over: he leaves the building before he goes on.
        f.rebuild(&map, (0..3).map(|x| (Tile::new(x, 6), Piece::Solid)));
        assert!(arrives(&mut f, &map, start, 10, 6).is_some());
    }

    #[test]
    fn a_mended_way_is_the_way_a_fresh_look_finds() {
        let map = GameMap::from_ascii(&format!("{}{}", "..............................\n".repeat(20), ".....^^^...~~~....mm..........\n".repeat(10)));
        let mut old = Flow::default();
        old.tread(&map, 0);
        let mut town: std::collections::BTreeMap<Tile, Piece> = Default::default();
        let roll = |n: i32, k: i32| crate::hash2_u32(n, k, 77) as i32;
        let kinds = [Piece::Solid, Piece::Solid, Piece::Road, Piece::Ditch, Piece::Rubble, Piece::Gate { team: 1, open: false }];
        let aims: Vec<(Aim, i32, i32)> =
            [(4, 4, false), (25, 9, false), (14, 27, true)].iter().zip(1..).map(|(&(x, y, service), place)| (Aim { team: 0, place, service }, x, y)).collect();
        for n in 0..400 {
            let t = Tile::new(roll(n, 0).rem_euclid(30), roll(n, 1).rem_euclid(30));
            // A block goes up, or whatever stands about here comes down.
            for by in (0..3).flat_map(|y| (0..3).map(move |x| t.step(x, y))) {
                if roll(n, 2).rem_euclid(5) < 3 {
                    town.insert(by, kinds[roll(n, 3).rem_euclid(6) as usize]);
                } else {
                    town.remove(&by);
                }
            }
            old.rebuild(&map, town.iter().map(|(t, p)| (*t, *p)));
            let mut new = Flow::default();
            new.tread(&map, 0);
            new.rebuild(&map, town.iter().map(|(t, p)| (*t, *p)));
            for k in 0..12 {
                let from = Tile::new(roll(n, 10 + k).rem_euclid(30), roll(n, 40 + k).rem_euclid(30));
                for &(aim, x, y) in &aims {
                    let ways = [&mut old, &mut new].map(|f| {
                        (f.cost_from(&map, aim, at(x, y), from), f.walk(&map, aim, at(x, y), from.centre(), V2::ZERO, crate::fx!("0.44")))
                    });
                    assert_eq!(ways[0], ways[1], "step {n}: {from:?} to {x},{y}");
                }
            }
        }
    }
}
