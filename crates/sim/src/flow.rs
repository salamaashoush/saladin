//! How townspeople find their way: for each place somebody walks to, the
//! distance of every tile around it, grown outward only as far as it is asked
//! for. A finished distance is the true shortest one, so an answer depends on
//! the ground and the buildings alone, never on who asked first. That is why
//! none of this is state.

use crate::map::{GameMap, Tile};
use crate::math::{Fx, V2, dist2, step_toward};
use crate::pathfinding::clear_straight_line;
use crate::map::Domain;
use fixed_map::Map as KeyMap;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Cost of one plain tile.
pub const TILE: u32 = 200;
/// Paved ground: three fifths faster than grass, whatever it runs over.
pub const PAVED: u32 = 125;
const GATE: u32 = u32::MAX;
const ROAD: u32 = u32::MAX - 1;
const DITCH: u32 = 800;
const RUBBLE: u32 = 600;
/// Nobody walks further than this for his work.
const LIMIT: u32 = 260 * TILE;
/// Tiles anybody will go round something, beyond four times the straight way.
const DETOUR: u32 = 60;
/// Changed tiles remembered.
const NEWS: usize = 1 << 14;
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
    /// How much of `Flow::news` it has taken in.
    heard: usize,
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
    /// What a tile costs with what stands on it: zero where nobody passes, and
    /// marks where it depends on who asks.
    fare: Vec<u32>,
    built: Vec<(u32, Piece)>,
    fields: KeyMap<Aim, Field>,
    /// Tiles that changed, and beside each its neighbours, oldest first.
    news: Vec<Tile>,
    spare: Vec<Field>,
    /// Tiles looked at since the last `tread`.
    pub worked: u32,
    now: u64,
}

/// How near the enemy is on foot, for every tile within his reach. Behind a
/// closed gate he is nowhere near.
#[derive(Default)]
pub struct Dread {
    size: i32,
    /// Half tiles, `Dread::NONE` where no enemy comes.
    steps: Vec<u8>,
    seen: Vec<u32>,
    open: [Vec<u32>; 4],
}

impl Dread {
    pub const NONE: u8 = u8::MAX;

    pub fn clear(&mut self) {
        for i in self.seen.drain(..) {
            self.steps[i as usize] = Dread::NONE;
        }
    }

    pub fn is_none(&self) -> bool {
        self.seen.is_empty()
    }

    pub fn at(&self, t: Tile) -> u8 {
        let on = !self.seen.is_empty() && t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size;
        if on { self.steps[(t.ty * self.size + t.tx) as usize] } else { Dread::NONE }
    }

    fn reach(&mut self, i: usize, d: u8) {
        if self.steps[i] > d {
            if self.steps[i] == Dread::NONE {
                self.seen.push(i as u32);
            }
            self.steps[i] = d;
            self.open[usize::from(d) % 4].push(i as u32);
        }
    }
}

fn passes(piece: Piece, team: u8) -> bool {
    match piece {
        Piece::Solid => false,
        Piece::Gate { team: his, open } => open || his == team,
        _ => true,
    }
}

/// What a tile costs to cross with nothing on it, zero where nobody walks.
fn bare(map: &GameMap, t: Tile) -> u32 {
    if !map.point_clear(Domain::Land, t.centre()) {
        0
    } else if map.tile(t).road {
        PAVED
    } else {
        (map.move_cost(Domain::Land, t) * i64::from(TILE)).to_num()
    }
}

fn fare(ground: u32, piece: Piece) -> u32 {
    match piece {
        _ if ground == 0 => 0,
        Piece::Solid => 0,
        Piece::Gate { .. } => GATE,
        Piece::Road => ROAD,
        Piece::Ditch => DITCH,
        Piece::Rubble => RUBBLE,
        Piece::Open => ground,
    }
}

fn charge(fare: u32, ground: u32, piece: Piece, team: u8, service: bool) -> Option<u32> {
    match fare {
        0 => None,
        GATE => passes(piece, team).then_some(ground),
        ROAD if service => Some(TILE * 3 / 5),
        ROAD => Some(PAVED),
        fare => Some(fare),
    }
}

/// What a tile costs to cross, for whoever asks without looking for a way.
pub fn toll(map: &GameMap, t: Tile, piece: Piece, team: u8, service: bool) -> Option<u32> {
    if t.tx < 0 || t.ty < 0 || t.tx >= map.size() || t.ty >= map.size() {
        return None;
    }
    let ground = bare(map, t);
    charge(fare(ground, piece), ground, piece, team, service)
}

impl Flow {
    /// Start over if this is other ground than last time.
    pub fn tread(&mut self, map: &GameMap, now: u64) {
        self.now = now;
        self.worked = 0;
        if self.digest == map.digest() && self.size == map.size() {
            return;
        }
        let size = map.size();
        let n = (size * size) as usize;
        *self = Flow { digest: map.digest(), size, now, ..Flow::default() };
        self.ground = (0..n as i32)
            .map(|i| bare(map, Tile::new(i % size, i / size)))
            .collect();
        self.links = vec![0; n];
        self.pieces = vec![Piece::Open; n];
        self.fare = self.ground.clone();
    }

    fn index(&self, t: Tile) -> Option<usize> {
        (t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size).then(|| (t.ty * self.size + t.tx) as usize)
    }

    /// Take over what now stands, one entry a tile, and mend the known ways.
    pub fn rebuild(&mut self, all: impl Iterator<Item = (Tile, Piece)>) {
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
        for &i in &changed {
            self.price(i as usize);
            let t = Tile::new(i as i32 % self.size, i as i32 / self.size);
            self.news.push(t);
            self.news.extend(STEPS.iter().map(|&(dx, dy)| t.step(dx, dy)));
        }
        // Whoever has not heard for this long starts afresh when he is asked.
        let old = self.news.len().saturating_sub(NEWS);
        self.news.drain(..old);
        let mut fields = std::mem::take(&mut self.fields);
        fields.retain(|_, f| {
            let keep = f.heard >= old && f.asked + 400 >= self.now;
            if keep {
                f.heard -= old;
            } else {
                self.spare.push(std::mem::take(f));
            }
            keep
        });
        self.fields = fields;
    }

    /// Mend a field by everything built or fallen since it was last used, and
    /// say how much work that was. What nobody asks for costs nothing.
    fn hear(&mut self, map: &GameMap, aim: Aim, f: &mut Field) -> u32 {
        if f.heard == self.news.len() {
            return 0;
        }
        let news = &self.news[f.heard..];
        let mut near: Vec<Tile> = news.iter().copied().filter(|&t| self.index(t).is_some()).collect();
        near.sort_unstable();
        near.dedup();
        f.heard = self.news.len();
        for n in 0..f.goals.len() {
            let t = f.goals[n];
            let Some(i) = self.index(t) else { continue };
            match self.cost(i, aim.team, aim.service) {
                Some(_) if f.at(self.size, t) != 0 => {
                    f.put(self.size, t, 0);
                    f.open(self.size, 0, i as u32);
                }
                None if f.at(self.size, t) == 0 => f.put(self.size, t, FAR),
                _ => {}
            }
        }
        let looked = near.len() as u32 + self.repair(map, aim, f, &near);
        self.worked += looked;
        looked
    }

    /// Mend a field after the tiles amid `near` changed. Whatever no longer has
    /// a neighbour to account for its cost is forgotten, nearest first, and the
    /// search takes up again around the hole; the rest is as good as new.
    fn repair(&mut self, map: &GameMap, aim: Aim, f: &mut Field, near: &[Tile]) -> u32 {
        let mut looked = 0;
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
            looked += 1;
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
        looked
    }

    fn cost(&self, i: usize, team: u8, service: bool) -> Option<u32> {
        charge(self.fare[i], self.ground[i], self.pieces[i], team, service)
    }

    fn price(&mut self, i: usize) {
        self.fare[i] = fare(self.ground[i], self.pieces[i]);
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

    /// Spread dread from where men of `team` stand, `far` half tiles about,
    /// beginning at `first`.
    pub fn dread(&mut self, map: &GameMap, team: u8, from: &[Tile], first: u8, far: u8, out: &mut Dread) {
        if out.steps.len() != self.ground.len() {
            *out = Dread { size: self.size, steps: vec![Dread::NONE; self.ground.len()], ..Dread::default() };
        }
        for &t in from {
            if let Some(i) = self.index(t) {
                out.reach(i, first);
            }
        }
        for d in first..=far {
            let mut now = std::mem::take(&mut out.open[usize::from(d) % 4]);
            for i in now.drain(..) {
                let i = i as usize;
                if out.steps[i] != d {
                    continue;
                }
                let links = self.links(map, i);
                for (n, (dx, dy)) in STEPS.into_iter().enumerate() {
                    let by = d + if n < 4 { 2 } else { 3 };
                    if by > far || links & (1 << n) == 0 {
                        continue;
                    }
                    let open = |x: i32, y: i32| self.cost((i as i32 + y * self.size + x) as usize, team, false).is_some();
                    if open(dx, dy) && (n < 4 || open(dx, 0) && open(0, dy)) {
                        out.reach((i as i32 + dy * self.size + dx) as usize, by);
                    }
                }
            }
            out.open[usize::from(d) % 4] = now;
        }
    }

    /// One stride further from the enemy, toward `home` where there is a choice.
    pub fn shrink_back(&mut self, map: &GameMap, team: u8, dread: &Dread, pos: V2, home: V2, reach: Fx) -> Option<V2> {
        let here = Tile::under(pos);
        let i = self.index(here)?;
        let aim = Aim { team, place: 0, service: false };
        let mut best = None;
        for (n, (dx, dy)) in STEPS.into_iter().enumerate() {
            let t = here.step(dx, dy);
            if dread.at(t) > dread.at(here) && self.step_cost(map, aim, i, n).is_some() {
                let rank = (Reverse(dread.at(t)), dist2(t.centre(), home), t);
                best = Some(best.map_or(rank, |b: (Reverse<u8>, Fx, Tile)| b.min(rank)));
            }
        }
        let to = step_toward(pos, best?.2.centre(), reach, crate::fx!("0.001")).pos;
        Some(if map.segment_clear(Domain::Land, pos, to) { to } else { here.centre() })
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
    fn field(&mut self, aim: Aim, goals: impl FnOnce(&mut Vec<Tile>), from: Option<Tile>) {
        if self.fields.contains_key(&aim) {
            return;
        }
        let mut f = self.spare.pop().unwrap_or_default();
        f.goals.clear();
        goals(&mut f.goals);
        f.focus = from.filter(|_| !aim.service);
        let side = (self.size + PAGE - 1) / PAGE;
        f.front.clear();
        f.used = 0;
        f.table.clear();
        f.table.resize((side * side) as usize, 0);
        f.heard = self.news.len();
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
        self.cost_within(map, aim, goals, from, LIMIT)
    }

    /// The same, for somebody who would not go if it cost more than `most`.
    pub fn cost_within(
        &mut self,
        map: &GameMap,
        aim: Aim,
        goals: impl FnOnce(&mut Vec<Tile>),
        from: Tile,
        most: u32,
    ) -> Option<u32> {
        // Nobody stands there, and asking would search the whole map to say so.
        self.cost(self.index(from)?, aim.team, aim.service)?;
        self.field(aim, goals, Some(from));
        let mut f = std::mem::take(self.fields.get_mut(&aim)?);
        f.asked = self.now;
        self.hear(map, aim, &mut f);
        let limit = f.furthest(from).min(most);
        let mut unbounded = u32::MAX;
        self.grow(map, aim, &mut f, Some(from), limit, &mut unbounded);
        let d = f.at(self.size, from);
        *self.fields.get_mut(&aim)? = f;
        (d <= limit).then_some(d)
    }

    /// What `cost_from` would say, if that is already known.
    pub fn known(&self, aim: Aim, from: Tile) -> Option<u32> {
        let f = self.fields.get(&aim).filter(|f| f.heard == self.news.len())?;
        let d = f.at(self.size, from);
        let settled = f.front.peek().is_none_or(|n| d.saturating_add(f.left(from)) < n.0.0);
        (settled && d <= f.furthest(from)).then_some(d)
    }

    /// Search on until the way from `from` is known, or everything within
    /// `limit` is, or `steps` tiles have been looked at. True when done.
    fn grow(&mut self, map: &GameMap, aim: Aim, f: &mut Field, from: Option<Tile>, limit: u32, steps: &mut u32) -> bool {
        let left = from.map_or(0, |t| f.left(t));
        while let Some(&Reverse((sum, i))) = f.front.peek() {
            // Past every tie as well, so that all the ways of equal length are
            // known and the choice between them is always the same.
            if from.is_some_and(|t| f.at(self.size, t).saturating_add(left) < sum) || sum > limit + left {
                return true;
            }
            if *steps == 0 {
                return false;
            }
            f.front.pop();
            *steps -= 1;
            self.worked += 1;
            let t = Tile::new(i as i32 % self.size, i as i32 / self.size);
            let d = sum - f.left(t);
            if d != f.at(self.size, t) {
                continue;
            }
            let Some(here) = self.cost(i as usize, aim.team, aim.service) else { continue };
            let links = self.links(map, i as usize);
            for (n, (dx, dy)) in STEPS.into_iter().enumerate() {
                if links & (1 << n) == 0 {
                    continue;
                }
                let j = (i as i32 + dy * self.size + dx) as usize;
                let Some(there) = self.cost(j, aim.team, aim.service) else { continue };
                let mut c = (here + there) / 2;
                if n >= 4 {
                    let shut = |by: i32| self.cost((i as i32 + by) as usize, aim.team, aim.service).is_none();
                    // Not between two corners.
                    if shut(dx) || shut(dy * self.size) {
                        continue;
                    }
                    c = (here + there) * 181 / 256;
                }
                let to = t.step(dx, dy);
                if d + c < f.at(self.size, to) {
                    f.put(self.size, to, d + c);
                    f.open(self.size, d + c, j as u32);
                }
            }
        }
        true
    }

    /// Look ahead for a way somebody will soon ask for, no more than `steps`
    /// tiles. It saves the asker the time and never changes the answer. Without
    /// `from`, everything within `reach` is looked at.
    pub fn foresee(
        &mut self,
        map: &GameMap,
        aim: Aim,
        goals: impl FnOnce(&mut Vec<Tile>),
        from: Option<Tile>,
        reach: u32,
        steps: &mut u32,
    ) -> bool {
        if *steps == 0 {
            return false;
        }
        self.field(aim, goals, from);
        let Some(mut f) = self.fields.get_mut(&aim).map(std::mem::take) else { return true };
        f.asked = self.now;
        // Hearing the news costs time as well.
        // Mending a tile is about half the work of finding one.
        *steps = steps.saturating_sub(self.hear(map, aim, &mut f) / 2);
        let done = self.grow(map, aim, &mut f, from, reach, steps);
        self.fields.insert(aim, f);
        done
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
    /// The longest way worth going from there.
    fn furthest(&self, from: Tile) -> u32 {
        let crow = self.goals.iter().map(|g| (g.tx - from.tx).abs().max((g.ty - from.ty).abs())).min().unwrap_or(0);
        ((crow as u32 * 4 + DETOUR) * TILE).min(LIMIT)
    }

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
        f.rebuild((0..11).map(|y| (Tile::new(5, y), Piece::Solid)));
        let around = f.cost_from(&map, HOME, at(10, 6), start).unwrap();
        assert!(around > straight + 4 * TILE);
        f.rebuild((0..12).map(|y| (Tile::new(5, y), Piece::Gate { team: 1, open: false })));
        assert_eq!(f.cost_from(&map, HOME, at(10, 6), start), None, "through an enemy's gate");
        assert_eq!(arrives(&mut f, &map, start, 10, 6), None);
        f.rebuild((1..11).map(|x| (Tile::new(x, 6), Piece::Road)));
        let paved = f.cost_from(&map, HOME, at(10, 6), start).unwrap();
        assert_eq!(paved, 9 * PAVED);
        // Built over: he leaves the building before he goes on.
        f.rebuild((0..3).map(|x| (Tile::new(x, 6), Piece::Solid)));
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
            old.rebuild(town.iter().map(|(t, p)| (*t, *p)));
            let mut new = Flow::default();
            new.tread(&map, 0);
            new.rebuild(town.iter().map(|(t, p)| (*t, *p)));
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
