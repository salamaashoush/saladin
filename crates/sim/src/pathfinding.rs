//! Finding a way over tiles and over the two layers of a castle. The search knows
//! nothing about domains or teams: a `Ground` answers for the one who asks.

use crate::fortress::Layer;
use crate::map::Tile;
use crate::math::{Fx, V2, dist};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

fn floor_i(v: Fx) -> i32 {
    v.floor().to_num::<i32>()
}

/// A place to stand: where, and on what.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Spot {
    pub at: V2,
    pub layer: Layer,
}

impl Spot {
    pub fn ground(at: V2) -> Spot {
        Spot { at, layer: Layer::Ground }
    }
}

/// The world as one mover meets it.
pub trait Ground {
    /// Tiles along each side.
    fn size(&self) -> i32;
    fn open(&self, t: Tile, layer: Layer) -> bool;
    /// What a tile costs to cross, open ground being one. Tiles cheaper than that
    /// are roads: they are taken when they lie near the straight way, and not
    /// looked for far afield.
    fn cost(&self, _: Tile, _: Layer) -> Fx {
        Fx::ONE
    }
    /// Whether a straight line stays on open ground.
    fn clear(&self, a: V2, b: V2, layer: Layer) -> bool {
        clear_straight_line(&|x, y| self.open(Tile::new(x, y), layer), a, b)
    }
    /// Whether a clear line over plain ground settles the matter without a search.
    fn direct(&self, _: V2, _: V2) -> bool {
        true
    }
    /// Whether two open neighbours are joined centre to centre. Asked for every
    /// step of a search, so a mover whose lines are dear to test remembers these.
    fn joined(&self, _: Tile, _: Tile, _: Layer) -> bool {
        true
    }
    /// Whether one may go from `from` on `layer` to the other layer of `to`.
    fn climbs(&self, _from: Tile, _layer: Layer, _to: Tile) -> bool {
        false
    }
}

/// Straight-line clearance by walking the grid: the segment
/// enters no blocked tile AND never slips diagonally between two blocked tiles
/// (the search's own corner rule).
pub fn clear_straight_line<P: Fn(i32, i32) -> bool>(passable: &P, a: V2, b: V2) -> bool {
    trace_line(passable, a, b, |_, _, _, _| true)
}

pub(crate) fn trace_line<P, V>(passable: &P, a: V2, b: V2, mut visit: V) -> bool
where
    P: Fn(i32, i32) -> bool,
    V: FnMut(i32, i32, Fx, Fx) -> bool,
{
    let mut cx = floor_i(a.x);
    let mut cy = floor_i(a.y);
    let ex = floor_i(b.x);
    let ey = floor_i(b.y);
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let step_x = if dx > Fx::ZERO { 1 } else { -1 };
    let step_y = if dy > Fx::ZERO { 1 } else { -1 };
    let inf = Fx::MAX;
    let t_delta_x = if cx == ex { inf } else { Fx::ONE.checked_div(dx.abs()).unwrap_or(inf) };
    let t_delta_y = if cy == ey { inf } else { Fx::ONE.checked_div(dy.abs()).unwrap_or(inf) };
    // A subpixel delta can cross a boundary. Its first crossing fraction fits
    // in 0..1 even when the distance between later crossings would overflow.
    let mut t_max_x = if cx == ex { inf } else {
        let f = a.x.floor();
        (if dx > Fx::ZERO { f + Fx::ONE - a.x } else { a.x - f }) / dx.abs()
    };
    let mut t_max_y = if cy == ey { inf } else {
        let f = a.y.floor();
        (if dy > Fx::ZERO { f + Fx::ONE - a.y } else { a.y - f }) / dy.abs()
    };
    if !passable(cx, cy) {
        return false;
    }
    let max_steps = (ex - cx).abs() + (ey - cy).abs() + 2;
    let mut guard = 0;
    let mut entry = Fx::ZERO;
    while (cx != ex || cy != ey) && guard <= max_steps {
        guard += 1;
        let exit = t_max_x.min(t_max_y).min(Fx::ONE);
        if !visit(cx, cy, entry, exit) {
            return false;
        }
        entry = exit;
        if t_max_x < t_max_y {
            cx += step_x;
            t_max_x = t_max_x.saturating_add(t_delta_x);
        } else if t_max_y < t_max_x {
            cy += step_y;
            t_max_y = t_max_y.saturating_add(t_delta_y);
        } else {
            if !passable(cx + step_x, cy) || !passable(cx, cy + step_y) {
                return false;
            }
            cx += step_x;
            cy += step_y;
            t_max_x = t_max_x.saturating_add(t_delta_x);
            t_max_y = t_max_y.saturating_add(t_delta_y);
        }
        // A line that ends on a boundary touches the tile beyond it, and must
        // not go in.
        if cx == ex {
            t_max_x = inf;
        }
        if cy == ey {
            t_max_y = inf;
        }
        if !passable(cx, cy) {
            return false;
        }
    }
    visit(cx, cy, entry, Fx::ONE)
}

fn line_cost(ground: &impl Ground, a: V2, b: V2, layer: Layer, limit: Fx) -> Option<Fx> {
    let length = dist(a, b);
    let mut cost = Fx::ZERO;
    trace_line(&|_, _| true, a, b, |x, y, entry, exit| {
        if exit > entry {
            cost += length * (exit - entry) * ground.cost(Tile::new(x, y), layer);
        }
        cost <= limit
    })
    .then_some(cost)
}

/// Rounding over the tiles of one leg.
const HAIR: Fx = crate::fx!("0.001");
const CLIMB: Fx = crate::fx!("3");
/// How much the search trusts the straight line to the goal. At 1.7 ways over
/// generated ground cost 4 in 100 more than the best and the search looks at a
/// quarter of the tiles; at 2 it is 8 in 100, and a detour begins to show.
const EAGER: Fx = crate::fx!("1.7");
const ROOT2: Fx = crate::fx!("1.4142135");
const AROUND: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
const NOBODY: u32 = u32::MAX;

/// What a search found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    /// Corners of the way, the start first. Straight and open between any two.
    pub points: Vec<Spot>,
    /// Whether it ends at the goal, and not merely as near as one can come.
    pub whole: bool,
    /// Tiles looked at, the measure of what the search cost.
    pub looked: usize,
}

#[derive(Clone, Copy, Default)]
struct Seen {
    turn: u32,
    done: bool,
    from: u32,
    cost: Fx,
}

/// Buffers of a search, kept between searches.
#[derive(Default)]
pub struct AStar {
    turn: u32,
    seen: Vec<Seen>,
    open: BinaryHeap<Reverse<(Fx, u32)>>,
}

impl AStar {
    pub fn new() -> AStar {
        AStar::default()
    }

    fn cost_of(&self, n: u32) -> Fx {
        let s = &self.seen[n as usize];
        if s.turn == self.turn { s.cost } else { Fx::MAX }
    }

    fn reach(&mut self, n: u32, cost: Fx, from: u32) {
        self.seen[n as usize] = Seen { turn: self.turn, done: false, from, cost };
    }

    /// The cheapest way, or one as near to the goal as `budget` tiles allow.
    /// Every leg is clear from end to end, so a mover may follow it blindly.
    pub fn search(&mut self, ground: &impl Ground, from: Spot, to: Spot, budget: usize) -> Way {
        let one_leg = |looked| Way { points: vec![from, to], whole: true, looked };
        if from.layer == to.layer
            && ground.direct(from.at, to.at)
            && ground.clear(from.at, to.at, from.layer)
            && line_cost(ground, from.at, to.at, from.layer, dist(from.at, to.at) + HAIR).is_some()
        {
            return one_leg(0);
        }
        let size = ground.size();
        let area = (size * size) as u32;
        if self.seen.len() != 2 * area as usize {
            self.seen = vec![Seen::default(); 2 * area as usize];
            self.turn = 0;
        }
        self.turn = self.turn.wrapping_add(1);
        if self.turn == 0 {
            self.seen.fill(Seen::default());
            self.turn = 1;
        }
        self.open.clear();

        let inside = |t: Tile| t.tx >= 0 && t.ty >= 0 && t.tx < size && t.ty < size;
        let node = |t: Tile, layer: Layer| (t.ty * size + t.tx) as u32 + layer as u32 * area;
        let place = |n: u32| {
            let (layer, i) = if n >= area { (Layer::Walkway, n - area) } else { (Layer::Ground, n) };
            (Tile::new(i as i32 % size, i as i32 / size), layer)
        };
        // Tiles whose middle can be walked to in a straight line from a point
        // that need not be in the middle of its own.
        let footholds = |s: Spot| {
            let home = Tile::under(s.at);
            let near = (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| home.step(dx, dy)));
            near.filter(move |&t| inside(t) && ground.open(t, s.layer) && ground.clear(s.at, t.centre(), s.layer))
                .map(move |t| (node(t, s.layer), dist(s.at, t.centre()) * ground.cost(t, s.layer)))
        };
        let goal = Tile::under(to.at);
        let guess = |t: Tile| {
            let (dx, dy) = ((t.tx - goal.tx).abs(), (t.ty - goal.ty).abs());
            let slack = Fx::from_num(dx.max(dy)) + (ROOT2 - Fx::ONE) * Fx::from_num(dx.min(dy)) - ROOT2;
            slack.max(Fx::ZERO) * EAGER
        };
        for (n, cost) in footholds(from) {
            self.reach(n, cost, NOBODY);
            self.open.push(Reverse((cost + guess(place(n).0), n)));
        }
        let ends: Vec<(u32, Fx)> = footholds(to).collect();
        let mut best: Option<(Fx, u32)> = None;
        let mut nearest: Option<(Fx, u32)> = None;
        let mut looked = 0;
        while let Some(Reverse((estimate, n))) = self.open.pop() {
            if looked >= budget || best.is_some_and(|(cost, _)| estimate >= cost) {
                break;
            }
            if self.seen[n as usize].done {
                continue;
            }
            self.seen[n as usize].done = true;
            looked += 1;
            let here = self.seen[n as usize].cost;
            let (t, layer) = place(n);
            if let Some((_, last)) = ends.iter().find(|e| e.0 == n) {
                let whole = (here + *last, n);
                best = Some(best.map_or(whole, |b| b.min(whole)));
            }
            let gap = (crate::math::dist2(t.centre(), to.at), n);
            nearest = Some(nearest.map_or(gap, |g| g.min(gap)));

            for (dx, dy) in AROUND {
                let next = t.step(dx, dy);
                if !inside(next) {
                    continue;
                }
                let slant = dx != 0 && dy != 0;
                if ground.open(next, layer)
                    && (!slant || (ground.open(t.step(dx, 0), layer) && ground.open(t.step(0, dy), layer)))
                    && ground.joined(t, next, layer)
                {
                    let length = if slant { ROOT2 } else { Fx::ONE };
                    self.offer(node(next, layer), here + length * ground.cost(next, layer), n, guess(next));
                }
                let other = if layer == Layer::Ground { Layer::Walkway } else { Layer::Ground };
                if !slant && ground.climbs(t, layer, next) {
                    self.offer(node(next, other), here + CLIMB, n, guess(next));
                }
            }
        }

        let (Some((_, last)), whole) = (best.or(nearest), best.is_some()) else {
            return Way { looked, ..Way::default() };
        };
        let mut steps = Vec::new();
        let mut n = last;
        while n != NOBODY {
            let (t, layer) = place(n);
            steps.push((Spot { at: t.centre(), layer }, self.seen[n as usize].cost));
            n = self.seen[n as usize].from;
        }
        steps.push((from, Fx::ZERO));
        steps.reverse();
        if whole {
            let (end, cost) = *steps.last().expect("a way has a start");
            steps.push((to, cost + dist(end.at, to.at) * ground.cost(goal, to.layer)));
        }
        Way { points: pull_straight(ground, &steps), whole, looked }
    }

    fn offer(&mut self, n: u32, cost: Fx, from: u32, guess: Fx) {
        // A tile once gone on from is not gone on from again: that is where an eager
        // search would lose what it has won.
        if cost < self.cost_of(n) && !(self.seen[n as usize].turn == self.turn && self.seen[n as usize].done) {
            self.reach(n, cost, from);
            self.open.push(Reverse((cost + guess, n)));
        }
    }
}

/// Drop every corner that can be cut without leaving open ground or paying more.
fn pull_straight(ground: &impl Ground, steps: &[(Spot, Fx)]) -> Vec<Spot> {
    let mut out = vec![steps[0].0];
    let mut held = 0;
    for i in 1..steps.len() {
        let ((a, paid), (b, cost)) = (steps[held], steps[i]);
        let straight = a.layer == b.layer
            && ground.clear(a.at, b.at, a.layer)
            && line_cost(ground, a.at, b.at, a.layer, cost - paid + HAIR).is_some();
        if !straight && i > held + 1 {
            held = i - 1;
            out.push(steps[held].0);
        }
    }
    let end = steps[steps.len() - 1].0;
    if out.last() != Some(&end) {
        out.push(end);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx;

    /// A drawn world: `#` is shut, `~` costs six, `s` is a stair and `w` a wall top.
    struct Drawn(Vec<Vec<char>>);

    impl Drawn {
        fn of(art: &str) -> Drawn {
            Drawn(art.lines().map(|l| l.trim().chars().collect()).collect())
        }
        fn at(&self, t: Tile) -> char {
            *self.0.get(t.ty as usize).and_then(|r| r.get(t.tx as usize)).unwrap_or(&'#')
        }
    }

    impl Ground for Drawn {
        fn size(&self) -> i32 {
            self.0.len() as i32
        }
        fn open(&self, t: Tile, layer: Layer) -> bool {
            match layer {
                Layer::Ground => matches!(self.at(t), '.' | '~'),
                Layer::Walkway => matches!(self.at(t), 's' | 'w'),
            }
        }
        fn cost(&self, t: Tile, _: Layer) -> Fx {
            if self.at(t) == '~' { fx!("6") } else { Fx::ONE }
        }
        fn climbs(&self, from: Tile, layer: Layer, to: Tile) -> bool {
            match layer {
                Layer::Ground => self.at(to) == 's',
                Layer::Walkway => self.at(from) == 's' && self.open(to, Layer::Ground),
            }
        }
    }

    fn at(x: i32, y: i32) -> Spot {
        Spot::ground(Tile::new(x, y).centre())
    }

    fn length(way: &Way) -> Fx {
        way.points.windows(2).map(|w| dist(w[0].at, w[1].at)).sum()
    }

    #[test]
    fn open_ground_is_one_straight_leg() {
        let g = Drawn::of(&"..........\n".repeat(10));
        let way = AStar::new().search(&g, at(1, 1), at(8, 5), 1000);
        assert_eq!(way.points, [at(1, 1), at(8, 5)]);
        assert_eq!((way.whole, way.looked), (true, 0));
    }

    #[test]
    fn a_way_goes_round_what_is_shut_or_dear() {
        for fill in ['#', '~'] {
            let art = "..........\n....X.....\n....X.....\n....X.....\n....X.....\n....X.....\n....X.....\n....X.....\n....X.....\n....X.....";
            let g = Drawn::of(&art.replace('X', &fill.to_string()));
            let way = AStar::new().search(&g, at(1, 3), at(8, 3), 1000);
            assert!(way.whole);
            let over = way.points.iter().any(|p| p.at.y < Fx::ONE);
            assert!(over, "{fill}: went straight through: {way:?}");
            for leg in way.points.windows(2) {
                assert!(g.clear(leg[0].at, leg[1].at, Layer::Ground));
            }
            assert!(length(&way) < fx!("10"), "{fill}: went {} tiles", length(&way));
        }
    }

    #[test]
    fn a_shut_place_is_approached_as_near_as_can_be() {
        let g = Drawn::of("........\n........\n...###..\n...#.#..\n...###..\n........\n........\n........");
        let way = AStar::new().search(&g, at(0, 0), at(4, 3), 1000);
        assert!(!way.whole);
        let end = way.points.last().unwrap().at;
        assert!(dist(end, at(4, 3).at) <= fx!("2"), "gave up at {end:?}");
    }

    #[test]
    fn a_wall_top_is_reached_by_its_stair_and_no_other_way() {
        let g = Drawn::of("........\n........\nswwwwwww\n........\n........\n........\n........\n........");
        let top = Spot { at: Tile::new(6, 2).centre(), layer: Layer::Walkway };
        let way = AStar::new().search(&g, at(6, 0), top, 1000);
        assert!(way.whole);
        let up = way.points.windows(2).find(|w| w[0].layer != w[1].layer).unwrap();
        assert_eq!(Tile::under(up[1].at), Tile::new(0, 2), "climbed elsewhere: {way:?}");
        // Over the wall and down the far side is a way too.
        let over = AStar::new().search(&g, at(6, 0), at(6, 5), 1000);
        assert!(over.whole && over.points.iter().any(|p| p.layer == Layer::Walkway));
    }

    #[test]
    fn a_line_never_slips_between_two_corners() {
        let shut = |x: i32, y: i32| !matches!((x, y), (1, 0) | (0, 1));
        assert!(!clear_straight_line(&shut, at(0, 0).at, at(1, 1).at));
        assert!(clear_straight_line(&|_, _| true, at(0, 0).at, at(1, 1).at));
    }
}
