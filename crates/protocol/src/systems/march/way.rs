//! The ground as one company meets it, and the way it takes over it.

use super::*;
use saladin_sim::pathfinding::clear_straight_line;
use saladin_sim::{AStar, BuildState, BuildingKind, Corridor, GameMap, Ground, Passes, Way};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// Joints between neighbouring tiles are dear to test where banks curve, and
/// never change during a match, so each is looked up once. A cache and no state:
/// it only remembers what the ground would answer again.
#[derive(Resource, Default)]
pub(in crate::systems) struct Joints {
    digest: u64,
    /// Two bits for each of four directions: known, and joined.
    known: Vec<AtomicU8>,
    works: u32,
    roads: bool,
    /// The land and the sea in the large.
    large: Vec<Passes>,
}

/// Buffers of every search a tick makes.
#[derive(Resource, Default)]
pub(in crate::systems) struct Paths {
    astar: AStar,
    corridor: Corridor,
}

impl Paths {
    /// The cheapest way, or one as near to the goal as `budget` tiles allow.
    pub(super) fn search(&mut self, lie: &Lie, from: Spot, to: Spot, budget: usize) -> Way {
        self.over(lie.joints, lie, lie.domain, from, to, budget)
    }

    pub fn over(&mut self, joints: &Joints, ground: &impl Ground, domain: Domain, from: Spot, to: Spot, budget: usize) -> Way {
        match joints.large.get(domain as usize).filter(|_| budget > 0) {
            Some(large) => large.search(&mut self.astar, &mut self.corridor, ground, from, to, budget),
            None => self.astar.search(ground, from, to, budget),
        }
    }
}

const TURNS: [(i32, i32); 4] = [(1, 0), (0, 1), (1, 1), (-1, 1)];

impl Joints {
    pub fn keep_up(&mut self, map: &Map, works: &Works) {
        let area = (map.size() * map.size()) as usize;
        let new = self.digest != map.digest() || self.known.len() != 2 * area;
        if new {
            self.digest = map.digest();
            self.known = std::iter::repeat_with(AtomicU8::default).take(2 * area).collect();
            self.large = [Domain::Land, Domain::Sea]
                .map(|d| {
                    let cost = |t: Tile| map.passable(d, t).then(|| if d == Domain::Land { map.move_cost(d, t) } else { Fx::ONE });
                    Passes::of(map.size(), cost, |a, b| self.joined(map, d, a, b))
                })
                .into();
        }
        if new || self.works != works.version {
            self.works = works.version;
            self.roads = (0..map.size()).any(|ty| {
                (0..map.size()).any(|tx| {
                    let t = Tile::new(tx, ty);
                    map.tile(t).road || works.cell(t).is_some_and(|c| c.kind == BuildingKind::Road)
                })
            });
        }
    }

    pub fn joined(&self, map: &GameMap, domain: Domain, a: Tile, b: Tile) -> bool {
        let (dx, dy) = (b.tx - a.tx, b.ty - a.ty);
        let (at, turn) = match TURNS.iter().position(|t| *t == (dx, dy)) {
            Some(turn) => (a, turn),
            None => (b, TURNS.iter().position(|t| *t == (-dx, -dy)).expect("neighbours")),
        };
        let Some(i) = map.index(at) else { return false };
        let Some(slot) = self.known.get(i + domain as usize * self.known.len() / 2) else {
            return map.segment_clear(domain, a.centre(), b.centre());
        };
        let bits = slot.load(Relaxed) >> (turn * 2);
        if bits & 1 != 0 {
            return bits & 2 != 0;
        }
        let joined = map.segment_clear(domain, a.centre(), b.centre());
        slot.fetch_or((1 | u8::from(joined) << 1) << (turn * 2), Relaxed);
        joined
    }
}

/// The ground as a company of one team and kind meets it.
pub(super) struct Lie<'a> {
    pub map: &'a Map,
    pub works: &'a Works,
    pub joints: &'a Joints,
    pub domain: Domain,
    pub team: u8,
    pub engine: bool,
    /// Horses take no stair and no ladder.
    pub mounted: bool,
}

const ROAD: Fx = fx!("1.3");
/// Marches shorter than this do not look for a road.
const SHORT_WAY: Fx = fx!("24");
/// This far from the middle of his company a man is no longer in its ranks.
const APART: Fx = fx!("10");

impl<'a> Lie<'a> {
    pub fn new(world: &'a World, map: &'a Map, joints: &'a Joints, team: u8, kind: CompanyKind) -> Lie<'a> {
        let def = company_def(kind);
        Lie { map, works: world.resource::<Works>(), joints, domain: def.domain, team, engine: def.role == Role::Engine, mounted: def.role == Role::Horse }
    }

    /// Whether one may be on this tile at this moment.
    pub fn may_stand(&self, t: Tile, layer: Layer) -> bool {
        self.map.passable(self.domain, t)
            && (self.domain == Domain::Sea || self.works.may_stand(self.team, t, layer, self.engine))
    }

    /// Whether a place may be taken up, by the time one gets to it.
    pub fn holds(&self, s: Spot) -> bool {
        self.open(Tile::under(s.at), s.layer) && self.map.point_clear(self.domain, s.at)
    }

    /// Speed over a tile, one being firm open ground.
    pub fn pace(&self, t: Tile, layer: Layer) -> Fx {
        if self.domain == Domain::Sea {
            return Fx::ONE;
        }
        let built = self.works.pace(t, layer);
        if layer == Layer::Walkway {
            return built;
        }
        let road = match self.works.cell(t) {
            Some(c) => c.kind == BuildingKind::Road && c.state == BuildState::Standing,
            None => self.map.contains(t) && self.map.tile(t).road,
        };
        if road { ROAD } else { built / self.map.move_cost(self.domain, t) }
    }

    /// One stride from `from` toward `to`, onto `wish` where the way changes
    /// layer. Slides along what blocks it; never leaves ground that holds.
    pub fn stride(&self, from: Spot, to: V2, wish: Layer) -> Spot {
        let home = Tile::under(from.at);
        // A wall may rise round a man, or a gate shut on him. He may still leave.
        let caught = !self.may_stand(home, from.layer);
        // Out from under a house, whichever side he makes for.
        let under = self.works.cell(home).map(|c| c.id).filter(|_| caught);
        let land = |p: V2| -> Option<Spot> {
            if p == from.at || !self.map.segment_clear(self.domain, from.at, p) {
                return None;
            }
            let t = Tile::under(p);
            if t == home {
                return Some(Spot { at: p, layer: from.layer });
            }
            if wish != from.layer && self.climbs(home, from.layer, t) {
                return Some(Spot { at: p, layer: wish });
            }
            if under.is_some() && self.works.cell(t).map(|c| c.id) == under && self.map.passable(self.domain, t) {
                return Some(Spot { at: p, layer: from.layer });
            }
            let straight = t.tx == home.tx || t.ty == home.ty;
            let corners = straight
                || (self.may_stand(Tile::new(t.tx, home.ty), from.layer)
                    && self.may_stand(Tile::new(home.tx, t.ty), from.layer));
            if self.may_stand(t, from.layer) && corners {
                return Some(Spot { at: p, layer: from.layer });
            }
            (caught && self.may_stand(t, Layer::Ground)).then_some(Spot { at: p, layer: Layer::Ground })
        };
        let sideways = V2::new(to.x, from.at.y);
        land(to).or_else(|| land(sideways)).or_else(|| land(V2::new(from.at.x, to.y))).unwrap_or(from)
    }

    /// Whether the tiles between two places are open. Banks that cut a corner of
    /// one are not seen: a man slides round those.
    pub fn in_sight(&self, a: V2, b: V2, layer: Layer) -> bool {
        clear_straight_line(&|x, y| self.open(Tile::new(x, y), layer), a, b)
    }

    /// Tiles of open ground from a point along a direction, up to `most`.
    pub fn room(&self, from: Spot, dir: V2, most: Fx) -> Fx {
        let half = fx!("0.5");
        let mut room = Fx::ZERO;
        while room < most {
            let next = (room + half).min(most);
            if !self.holds(Spot { at: from.at.add(dir.scale(next)), layer: from.layer }) {
                break;
            }
            room = next;
        }
        room
    }
}

impl Ground for Lie<'_> {
    fn size(&self) -> i32 {
        self.map.size()
    }

    /// A friendly gate counts as a way through while it is shut: it opens for
    /// those who come to it.
    fn open(&self, t: Tile, layer: Layer) -> bool {
        self.map.passable(self.domain, t)
            && (self.domain == Domain::Sea
                || self.works.may_plan(self.team, (t, layer), (t, layer), self.engine))
    }

    fn cost(&self, t: Tile, layer: Layer) -> Fx {
        if self.domain == Domain::Sea {
            return Fx::ONE;
        }
        Fx::ONE / self.pace(t, layer)
    }

    fn clear(&self, a: V2, b: V2, layer: Layer) -> bool {
        self.map.segment_clear(self.domain, a, b)
            && (self.domain == Domain::Sea || clear_straight_line(&|x, y| self.open(Tile::new(x, y), layer), a, b))
    }

    fn direct(&self, a: V2, b: V2) -> bool {
        !self.joints.roads || self.domain == Domain::Sea || dist2(a, b) < SHORT_WAY * SHORT_WAY
    }

    fn joined(&self, a: Tile, b: Tile, _: Layer) -> bool {
        self.joints.joined(self.map, self.domain, a, b)
    }

    fn climbs(&self, from: Tile, layer: Layer, to: Tile) -> bool {
        let other = if layer == Layer::Ground { Layer::Walkway } else { Layer::Ground };
        self.domain == Domain::Land
            && !self.mounted
            && (from.tx - to.tx).abs() + (from.ty - to.ty).abs() == 1
            && self.map.passable(Domain::Land, to)
            && self.works.may_step(self.team, (from, layer), (to, other), self.engine)
    }
}

/// The same ground walked backwards, from where one would arrive.
struct Backwards<'a, 'b>(&'b Lie<'a>);

impl Ground for Backwards<'_, '_> {
    fn size(&self) -> i32 {
        self.0.size()
    }
    fn open(&self, t: Tile, layer: Layer) -> bool {
        self.0.open(t, layer)
    }
    fn joined(&self, a: Tile, b: Tile, layer: Layer) -> bool {
        self.0.joined(a, b, layer)
    }
    fn climbs(&self, from: Tile, layer: Layer, to: Tile) -> bool {
        let other = if layer == Layer::Ground { Layer::Walkway } else { Layer::Ground };
        self.0.climbs(to, other, from)
    }
}

/// Tiles in the largest place that is recognised as shut from its inside.
const YARD: usize = 2_500;

/// Whether nothing leads into the place of `goal`. A closed castle is soon looked
/// over from within, and from without only after all the country round it.
pub(super) fn shut_in(lie: &Lie, paths: &mut Paths, goal: Spot, from: Spot, spent: &mut usize) -> bool {
    let way = paths.astar.search(&Backwards(lie), goal, from, YARD);
    *spent += way.looked;
    !way.whole && way.looked < YARD
}

/// The man a way is laid from: the first of the front rank, unless he has been
/// left somewhere apart from the rest.
pub(super) fn vanguard(men: &[Man], middle: V2) -> Spot {
    let first = &men[0];
    let him = if dist2(first.body.pos, middle) <= APART * APART {
        first
    } else {
        men.iter().min_by_key(|m| (dist2(m.body.pos, middle), m.id)).expect("a company has men")
    };
    Spot { at: him.body.pos, layer: him.body.layer }
}

/// Where the standard sets out from: amid the men, on ground they share. A house
/// may have gone up round the foremost of them, and no way leads out of that.
pub(super) fn foothold(lie: &Lie, middle: V2, front: Spot) -> Spot {
    let amid = Spot { at: middle, layer: front.layer };
    let caught = !lie.open(Tile::under(front.at), front.layer);
    match lie.holds(amid) && (caught || lie.clear(front.at, middle, front.layer)) {
        true => amid,
        false if caught => beside(lie, front, front.at).unwrap_or(front),
        false => front,
    }
}

/// Where to stand for an order whose own point cannot be stood on: the nearest
/// tile to it that holds, on the mover's side.
pub(super) fn beside(lie: &Lie, goal: Spot, from: V2) -> Option<Spot> {
    if lie.holds(goal) {
        return Some(goal);
    }
    let home = Tile::under(goal.at);
    let connected = |t: Tile| lie.map.connected(lie.domain, from, t.centre());
    for r in 0..=10 {
        let ring = (-r..=r).flat_map(|dy: i32| (-r..=r).map(move |dx: i32| (dx, dy)));
        let best = ring
            .filter(|(dx, dy)| dx.abs().max(dy.abs()) == r)
            .map(|(dx, dy)| home.step(dx, dy))
            .filter(|&t| lie.holds(Spot { at: t.centre(), layer: goal.layer }) && connected(t))
            .min_by_key(|t| (dist2(t.centre(), goal.at) + dist2(t.centre(), from) / 1000, *t));
        if let Some(t) = best {
            return Some(Spot { at: t.centre(), layer: goal.layer });
        }
    }
    None
}

/// A way for `team` over ground, water and walls, around everything built; the
/// start is left out, and nothing comes back when there is none.
pub fn path_between(world: &World, astar: &mut AStar, team: u8, kind: CompanyKind, from: Spot, to: Spot) -> Vec<Spot> {
    let map = world.resource::<Map>();
    if !map.connected(company_def(kind).domain, from.at, to.at) {
        return Vec::new();
    }
    let none = Joints::default();
    let joints = world.get_resource::<Joints>().unwrap_or(&none);
    let lie = Lie::new(world, map, joints, team, kind);
    let way = match joints.large.get(lie.domain as usize) {
        Some(large) => large.search(astar, &mut Corridor::default(), &lie, from, to, ROUTE_BUDGET),
        None => astar.search(&lie, from, to, ROUTE_BUDGET),
    };
    if way.whole { way.points[1..].to_vec() } else { Vec::new() }
}
