//! Walls as places: who may stand where on them, gates, garrisons, falling and
//! fire. The besieger's side of it is in `siege`.

use crate::commands::{raze, turn_out};
use crate::*;
use saladin_sim::fortress::{self, STAIR_FOOT, Vantage};
use saladin_sim::structures::{Footing, joins_walls};
use saladin_sim::{
    BuildState, BuildingKind, CompanyKind, Domain, Drill, Fx, Goods, Layer, Order, Role, Task, Tile,
    V2, company_def, dist, dist2, fx,
};
use std::ops::Range;

/// Friends this near an automatic gate open it, enemies this near shut it.
const GATE_CALL: Fx = fx!("3.5");
const GATE_FEAR: Fx = fx!("9");
/// Near enough to throw a bucket.
const HAND: Fx = fx!("1.5");
/// Share of his health a man loses when the wall under him goes.
const FALL_SHARE: i32 = 5;
/// A company goes in once its standard is this near the door, and takes along
/// whoever of it is within hail.
const DOOR: Fx = fx!("2");
const HAIL: Fx = fx!("6");
/// So many pass a door at once.
const ABREAST: usize = 2;
/// A piece hit this lately is not mended.
pub const REST_BEFORE_MENDING: u64 = 10 * TICKS_PER_SECOND;
/// Burning pitch, per second.
const PITCH_BURN: i32 = 15;
const STAKE_WOUND: i32 = 30;
/// So many of the owner's men on or beside a burning piece fight the fire, and
/// every second they do shortens it by so much more.
const BUCKETS: usize = 4;
const QUENCH: u64 = 3 * TICKS_PER_SECOND;
/// Chance per second, in thousandths, that fire crosses to a neighbour in dry country.
const FIRE_LEAPS: u32 = 40;

/// Everything here. It runs between `SimSet::March` and `SimSet::Fight`, with the
/// besieger's work right after it.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CastleWork;

pub(super) fn add(schedule: &mut Schedule) {
    // Between the sets, so neither March nor Fight can be caught half way.
    schedule.add_systems(
        (
            footing,
            (read, gates, obstacles, garrison, fire.run_if(super::every(20))).chain().run_if(super::every(4)),
        )
            .chain()
            .in_set(CastleWork)
            .after(SimSet::March)
            .before(SimSet::Fight)
            .run_if(super::running),
    );
}

impl Works {
    /// Whether one man of `team` may take this one step, both layers considered.
    /// The tiles touch: along an edge for a change of layer, and for a corner step
    /// the caller asks about the two edge tiles as well. Stairs are entered only
    /// from their foot, towers and gatehouses only by the owner's side, and rubble
    /// is a ramp up a low wall for anyone.
    pub fn may_step(&self, team: u8, from: (Tile, Layer), to: (Tile, Layer), engine: bool) -> bool {
        if !self.may_stand(team, to.0, to.1, engine) {
            return false;
        }
        match (from.1, to.1) {
            (Layer::Ground, Layer::Walkway) => self.climbs(team, from.0, to.0, true, engine),
            (Layer::Walkway, Layer::Ground) => self.climbs(team, to.0, from.0, false, engine),
            _ => true,
        }
    }

    /// As `may_step`, but a friendly gate that is merely closed counts as open, for
    /// it will be by the time they reach it. For laying routes.
    pub fn may_plan(&self, team: u8, from: (Tile, Layer), to: (Tile, Layer), engine: bool) -> bool {
        self.may_step(team, from, to, engine)
            || (from.1 == Layer::Ground
                && to.1 == Layer::Ground
                && self.cell(to.0).is_some_and(|c| {
                    c.team == team
                        && !c.barred
                        && c.state == BuildState::Standing
                        && matches!(c.footing(), Footing::Gate(_))
                }))
    }

    fn climbs(&self, team: u8, down: Tile, up: Tile, going_up: bool, engine: bool) -> bool {
        if (down.tx - up.tx).abs() + (down.ty - up.ty).abs() != 1 {
            return false;
        }
        let Some(c) = self.cell(up) else { return false };
        let welcome = c.team == team || !going_up;
        if engine {
            return c.kind == BuildingKind::GreatTower && welcome;
        }
        // A heap of stones is a ramp up a low wall and no use against a high one.
        let heap = self.cell(down).is_some_and(|d| d.state == BuildState::Rubble);
        if heap && (!going_up || fortress::ladders_reach(c.kind, c.level)) {
            return true;
        }
        match c.footing() {
            Footing::Climb(_) if c.kind == BuildingKind::Stair => {
                let (dx, dy) = STAIR_FOOT[usize::from(c.facing % 4)];
                down == up.step(dx, dy)
            }
            Footing::Climb(_) | Footing::Gate(_) => welcome,
            _ => c.ladder == Some(down),
        }
    }

    /// Whether men standing in these two places can strike each other hand to hand.
    pub fn in_touch(&self, a: (Tile, Layer), b: (Tile, Layer)) -> bool {
        // Whose door it is does not matter to two men already fighting in it.
        let way =
            |down: Tile, up: Tile| self.cell(up).is_some_and(|c| self.climbs(c.team, down, up, true, false));
        let between = match (a.1, b.1) {
            (Layer::Ground, Layer::Walkway) => way(a.0, b.0),
            (Layer::Walkway, Layer::Ground) => way(b.0, a.0),
            _ => true,
        };
        fortress::in_touch(a.1, b.1, between)
    }

    /// Share of his speed a man keeps on this tile.
    pub fn pace(&self, t: Tile, layer: Layer) -> Fx {
        let Some(c) = self.cell(t) else { return Fx::ONE };
        match (layer, c.state) {
            (Layer::Walkway, _) if c.kind == BuildingKind::Stair || c.ladder.is_some() => {
                fortress::CLIMB_PACE
            }
            (Layer::Walkway, _) => Fx::ONE,
            (_, BuildState::Rubble) => fortress::RUBBLE_PACE,
            (_, BuildState::Standing) => match c.kind {
                BuildingKind::Ditch => fortress::DITCH_PACE,
                BuildingKind::Stakes => fortress::STAKES_PACE,
                _ => Fx::ONE,
            },
            _ => Fx::ONE,
        }
    }

    /// What the place gives whoever fights from it.
    pub fn vantage(&self, t: Tile, layer: Layer) -> Vantage {
        match (self.cell(t), layer) {
            (Some(c), Layer::Walkway) if c.state == BuildState::Standing => {
                fortress::vantage(c.kind, c.level)
            }
            (Some(c), Layer::Ground) if c.state == BuildState::Rubble => Vantage::RUBBLE,
            _ => Vantage::FLAT,
        }
    }

    /// Share of an arrow's damage a man is spared by where he and the bowman stand.
    pub fn cover(&self, bow: (V2, Layer), mark: (V2, Layer)) -> Fx {
        let own = self.vantage(Tile::under(mark.0), mark.1).cover;
        let leaning = match (bow.1, mark.1, self.cell(Tile::under(bow.0))) {
            (Layer::Walkway, Layer::Ground, Some(c)) => {
                fortress::dead_ground(c.kind, saladin_sim::dist(bow.0, mark.0))
            }
            _ => Fx::ZERO,
        };
        own.max(leaning)
    }

    pub fn walkway(&self, t: Tile) -> bool {
        self.cell(t).is_some_and(|c| c.state == BuildState::Standing && fortress::height(c.kind, c.level) > 0)
    }

    /// Places for `men` along the wall walk nearest `start`, one to a tile until
    /// the walk is full and then between them. Stairs are kept clear.
    pub fn posts(&self, team: u8, start: Tile, men: usize, engine: bool, out: &mut Vec<V2>) {
        const LONGEST: usize = 24;
        out.clear();
        let on = |t: Tile| self.may_stand(team, t, Layer::Walkway, engine);
        if men == 0 || !on(start) {
            return;
        }
        out.push(start.centre());
        let mut next = 0;
        while next < out.len() && out.len() < men.min(LONGEST) + 4 {
            let t = Tile::under(out[next]);
            next += 1;
            for (dx, dy) in STAIR_FOOT {
                let s = t.step(dx, dy);
                if on(s) && !out.contains(&s.centre()) {
                    out.push(s.centre());
                }
            }
        }
        let stair = |p: &V2| self.cell(Tile::under(*p)).is_some_and(|c| c.kind == BuildingKind::Stair);
        if !out.iter().all(stair) {
            out.retain(|p| !stair(p));
        }
        out.truncate(men);
        let tiles = out.len();
        for n in tiles..men {
            let (dx, dy) = [(0, 0), (1, 1), (-1, -1), (1, -1), (-1, 1)][n / tiles % 5];
            let third = fx!("0.3");
            out.push(out[n % tiles].add(V2::new(third * dx, third * dy)));
        }
    }
}

/// Whether raising these tiles as solid wall would leave the player's Keep with
/// no way out for `reach` tiles around it. The ghost warns with it and offers a gate.
pub fn seals_in(world: &World, player: u64, wall: &[Tile], reach: i32) -> bool {
    let Some(mut all) = world.try_query::<(&Owner, &Building)>() else { return false };
    let Some(keep) =
        all.iter(world).find(|(o, b)| o.0 == player && b.kind == BuildingKind::Keep).map(|(_, b)| *b)
    else {
        return false;
    };
    let (map, works) = (world.resource::<Map>(), world.resource::<Works>());
    let home = Tile::under(keep.centre());
    let wall: bevy_platform::collections::HashSet<Tile> = wall.iter().copied().collect();
    let team = get::<Realm>(world, player).map_or(works::NEUTRAL, |r| r.team);
    let open = |t: Tile| {
        map.passable(Domain::Land, t)
            && !wall.contains(&t)
            && works.may_plan(team, (t, Layer::Ground), (t, Layer::Ground), false)
    };
    let mut line = saladin_sim::placement::border(keep.kind, keep.at, keep.facing);
    line.retain(|&t| open(t));
    let mut seen: bevy_platform::collections::HashSet<Tile> = line.iter().copied().collect();
    let mut next = 0;
    while let Some(&t) = line.get(next) {
        next += 1;
        if (t.tx - home.tx).abs().max((t.ty - home.ty).abs()) >= reach {
            return false;
        }
        line.extend(STAIR_FOOT.map(|(x, y)| t.step(x, y)).into_iter().filter(|&s| open(s) && seen.insert(s)));
    }
    true
}

/// Whether builders may mend a piece now.
pub fn may_mend(world: &World, building: u64) -> bool {
    let tick = world.resource::<Tick>().0;
    calm(tick, get::<Struck>(world, building), get::<Burning>(world, building).is_some())
}

/// Nobody mends what is on fire or was struck a moment ago.
pub(super) fn calm(tick: u64, struck: Option<&Struck>, burning: bool) -> bool {
    !burning && struck.is_none_or(|s| tick >= s.0 + REST_BEFORE_MENDING)
}

/// Everybody afoot, read once and shared by the castle's and the besieger's work.
#[derive(Resource, Default)]
pub(super) struct Field {
    pub men: Vec<Man>,
    pub bands: Vec<Band>,
    teams: Vec<(u64, u8)>,
    side: i32,
    first: Vec<u32>,
    next: Vec<u32>,
}

#[derive(Clone, Copy)]
pub(super) struct Man {
    pub id: u64,
    pub entity: Entity,
    /// Zero for settlers, commanders and carriers.
    pub company: u64,
    pub team: u8,
    pub kind: CompanyKind,
    pub pos: V2,
    pub layer: Layer,
    pub host: u64,
}

impl Man {
    pub fn tile(&self) -> Tile {
        Tile::under(self.pos)
    }

    /// What sight knows him by.
    pub fn name(&self) -> u64 {
        if self.company == 0 { self.id } else { self.company }
    }

    fn afoot(&self) -> bool {
        self.host == 0 && self.layer == Layer::Ground
    }
}

/// A company with its men.
#[derive(Clone)]
pub(super) struct Band {
    pub id: u64,
    pub entity: Entity,
    pub owner: u64,
    pub team: u8,
    pub kind: CompanyKind,
    pub order: Order,
    pub anchor: V2,
    pub broken: bool,
    pub men: Range<usize>,
}

const BUCKET: i32 = 8;
const NOBODY: u32 = u32::MAX;

impl Field {
    pub fn team(&self, owner: u64) -> u8 {
        self.teams.iter().find(|t| t.0 == owner).map_or(works::NEUTRAL, |t| t.1)
    }

    pub fn of(&self, band: &Band) -> &[Man] {
        &self.men[band.men.clone()]
    }

    fn read(&mut self, world: &mut World) {
        self.teams.clear();
        self.teams.extend(world.query::<(&GameId, &Realm)>().iter(world).map(|(id, r)| (id.0, r.team)));
        self.teams.sort_unstable();
        self.men.clear();
        let mut all = world.query_filtered::<(
            Entity,
            &GameId,
            &Owner,
            &Body,
            Option<&Member>,
            Option<&Soldier>,
            Option<&Housed>,
            Option<&Health>,
        ), Without<Building>>();
        for (entity, id, owner, b, member, soldier, housed, health) in all.iter(world) {
            if health.is_some_and(|h| h.hp <= 0) {
                continue;
            }
            self.men.push(Man {
                id: id.0,
                entity,
                company: member.map_or(0, |m| m.0),
                team: self.teams.iter().find(|t| t.0 == owner.0).map_or(works::NEUTRAL, |t| t.1),
                kind: soldier.map_or(CompanyKind::Levy, |s| s.kind),
                pos: b.pos,
                layer: b.layer,
                host: housed.map_or(0, |h| h.host),
            });
        }
        self.men.sort_unstable_by_key(|m| (m.company, m.id));
        self.bands.clear();
        let mut companies = world.query::<(Entity, &GameId, &Owner, &Company, &Orders, &Route, &Nerve)>();
        for (entity, id, owner, c, orders, route, nerve) in companies.iter(world) {
            let start = self.men.partition_point(|m| m.company < id.0);
            let end = start + self.men[start..].partition_point(|m| m.company == id.0);
            if start == end {
                continue;
            }
            self.bands.push(Band {
                id: id.0,
                entity,
                owner: owner.0,
                team: self.team(owner.0),
                kind: c.kind,
                order: orders.now,
                anchor: route.anchor,
                broken: nerve.broken,
                men: start..end,
            });
        }
        self.bands.sort_unstable_by_key(|b| b.id);

        self.side = world.resource::<Map>().size() / BUCKET + 1;
        self.first.clear();
        self.first.resize((self.side * self.side) as usize, NOBODY);
        self.next.clear();
        self.next.resize(self.men.len(), NOBODY);
        for (i, m) in self.men.iter().enumerate().rev() {
            if let Some(b) = self.bucket(m.tile()) {
                self.next[i] = std::mem::replace(&mut self.first[b], i as u32);
            }
        }
    }

    fn bucket(&self, t: Tile) -> Option<usize> {
        let (x, y) = (t.tx.div_euclid(BUCKET), t.ty.div_euclid(BUCKET));
        ((0..self.side).contains(&x) && (0..self.side).contains(&y)).then_some((y * self.side + x) as usize)
    }

    /// Everyone within `reach`, in an order every machine shares.
    pub fn near(&self, p: V2, reach: Fx) -> impl Iterator<Item = &Man> {
        let r = reach.ceil().to_num::<i32>();
        let (lo, hi) = (Tile::under(p).step(-r, -r), Tile::under(p).step(r, r));
        let rows = lo.ty.div_euclid(BUCKET)..=hi.ty.div_euclid(BUCKET);
        rows.flat_map(move |y| (lo.tx.div_euclid(BUCKET)..=hi.tx.div_euclid(BUCKET)).map(move |x| (x, y)))
            .filter_map(|(x, y)| self.bucket(Tile::new(x * BUCKET, y * BUCKET)))
            .flat_map(move |b| {
                let mut at = self.first[b];
                std::iter::from_fn(move || {
                    let man = self.men.get(at as usize)?;
                    at = self.next[at as usize];
                    Some(man)
                })
            })
            .filter(move |m| dist2(m.pos, p) <= reach * reach)
    }
}

/// Squared distance from a point to the edge of a footprint; zero inside it.
pub(super) fn gap2(b: &Building, p: V2) -> Fx {
    let (w, d) = saladin_sim::placement::turned(b.def().size, b.facing);
    let past = |v: Fx, lo: i32, len: i32| {
        let lo = Fx::from_num(lo);
        (lo - v).max(v - lo - Fx::from_num(len)).max(Fx::ZERO)
    };
    let (x, y) = (past(p.x, b.at.tx, w), past(p.y, b.at.ty, d));
    x * x + y * y
}

pub(super) fn within(b: &Building, p: V2, reach: Fx) -> bool {
    gap2(b, p) <= reach * reach
}

/// Nobody stands on air: whoever's wall has gone lands among the stones.
fn footing(works: Res<Works>, mut men: Query<(&mut Body, &mut Health), Without<Housed>>) {
    for (mut b, mut h) in &mut men {
        if b.layer == Layer::Walkway && !works.walkway(Tile::under(b.pos)) {
            b.layer = Layer::Ground;
            h.hp -= h.max / FALL_SHARE;
        }
    }
}

fn read(world: &mut World) {
    let mut field = world.remove_resource::<Field>().unwrap_or_default();
    field.read(world);
    world.insert_resource(field);
}

/// A gate cannot close on a man standing in it, and whoever holds the room above
/// works the windlass.
fn gates(
    field: Res<Field>,
    vision: Res<Vision>,
    works: Res<Works>,
    mut all: Query<(&Building, &Owner, &mut Gate)>,
) {
    for (b, owner, mut gate) in all.iter_mut().filter(|(b, ..)| b.standing()) {
        let (middle, team) = (b.centre(), field.team(owner.0));
        let (mut friend, mut enemy, mut blocked, mut held, mut taken) = (false, false, false, false, 0);
        for m in field.near(middle, GATE_FEAR).filter(|m| m.host == 0) {
            let here = within(b, m.pos, Fx::ZERO) && works.cell(m.tile()).is_some_and(|c| c.kind == b.kind);
            if here && m.layer == Layer::Walkway {
                if m.team == team {
                    held = true;
                } else {
                    taken += 1;
                }
            }
            blocked |= here && m.layer == Layer::Ground;
            if m.team == team {
                friend |= m.layer == Layer::Ground && dist2(m.pos, middle) <= GATE_CALL * GATE_CALL;
            } else {
                enemy |= vision.spots(team, m.name());
            }
        }
        let seized = taken >= 2 && !held;
        let open = seized || blocked && gate.open || fortress::gate_open(gate.stance, friend, enemy);
        if open != gate.open {
            gate.open = open;
        }
    }
}

/// Stakes and ditches take the run out of a charge.
fn obstacles(
    field: Res<Field>,
    works: Res<Works>,
    mut drills: Query<&mut DrillState>,
    mut health: Query<&mut Health>,
) {
    for band in &field.bands {
        if drills.get(band.entity).map_or(true, |d| d.drill != Drill::Charge) {
            continue;
        }
        let mut stopped = false;
        for m in field.of(band).iter().filter(|m| m.afoot()) {
            let Some(c) = works.cell(m.tile()).filter(|c| c.state == BuildState::Standing) else { continue };
            let stakes = c.kind == BuildingKind::Stakes;
            stopped |= stakes || c.kind == BuildingKind::Ditch;
            if stakes
                && company_def(m.kind).role == Role::Horse
                && let Ok(mut h) = health.get_mut(m.entity)
            {
                h.hp -= STAKE_WOUND;
            }
        }
        if stopped && let Ok(mut d) = drills.get_mut(band.entity) {
            d.drill = Drill::None;
        }
    }
}

/// Companies told to occupy a tower, keep or camp go in at the door two at a
/// time, and come out when they are told anything else.
fn garrison(world: &mut World) {
    let field = world.remove_resource::<Field>().unwrap_or_default();
    let mut inside: Vec<(u64, u64)> =
        field.men.iter().filter(|m| m.host != 0 && m.company != 0).map(|m| (m.host, m.company)).collect();
    inside.sort_unstable();
    inside.dedup();
    for band in &field.bands {
        let wanted = (band.order.task == Task::Occupy && !band.broken).then_some(band.order.subject);
        let men = field.of(band);
        let host = men.iter().map(|m| m.host).find(|&h| h != 0);
        if let Some(port) = host.filter(|&h| get::<Passage>(world, h).is_some_and(|p| p.company == band.id)) {
            under_ground(world, &field, band, men, port);
            continue;
        }
        if let Some(port) = wanted.and_then(|id| own_port(world, &field, band, id)) {
            let within = host.and_then(|h| get::<Building>(world, h)).copied();
            let busy = inside.iter().any(|(h, c)| *h == port && *c != band.id);
            if within.is_some_and(|b| b.kind == BuildingKind::Keep) && men.iter().all(|m| Some(m.host) == host) {
                if !busy {
                    go_under(world, band, men, port, false);
                    inside.push((port, band.id));
                }
                continue;
            }
            if host == Some(port) && men.iter().all(|m| m.host == port) && keep_of(world, band.owner).is_some() {
                go_under(world, band, men, port, true);
                continue;
            }
        }
        if let Some(host) = host.filter(|&h| Some(h) != wanted && get::<Building>(world, h).is_some()) {
            step_out(world, band, men, host);
            continue;
        }
        let Some(target) = wanted.filter(|_| men.iter().any(|m| m.host == 0)) else { continue };
        let (Some(b), Some(owner)) = (get::<Building>(world, target).copied(), get::<Owner>(world, target))
        else {
            continue;
        };
        let taken = inside.iter().filter(|(h, c)| *h == target && *c != band.id).count();
        // A sally port leads to one man's Keep, so his allies have no use for it.
        if field.team(owner.0) != band.team
            || b.kind == BuildingKind::Postern && owner.0 != band.owner
            || !admits(&b, band.kind)
            || taken >= usize::from(b.def().garrison)
        {
            continue;
        }
        if !within(&b, band.anchor, DOOR) {
            continue;
        }
        let mut outside: Vec<&Man> = men.iter().filter(|m| m.host == 0 && within(&b, m.pos, HAIL)).collect();
        outside.sort_unstable_by_key(|m| (gap2(&b, m.pos), m.id));
        for m in outside.into_iter().take(ABREAST) {
            if m.layer == Layer::Walkway && !within(&b, m.pos, Fx::ZERO) {
                continue;
            }
            world.entity_mut(m.entity).insert(Housed { host: target });
            if let Some(mut body) = world.get_mut::<Body>(m.entity) {
                (body.pos, body.layer) = (b.centre(), Layer::Ground);
            }
            inside.push((target, band.id));
        }
    }
    world.insert_resource(field);
}

/// Which companies find room in a building. Walls and gatehouses are stood on,
/// not entered; a great tower has a platform for one engine.
pub(super) fn admits(b: &Building, kind: CompanyKind) -> bool {
    let role = company_def(kind).role;
    b.standing()
        && match b.kind {
            BuildingKind::Keep | BuildingKind::Camp => role != Role::Engine,
            BuildingKind::Tower | BuildingKind::Postern => matches!(role, Role::Foot | Role::Missile),
            BuildingKind::GreatTower => matches!(role, Role::Foot | Role::Missile | Role::Engine),
            _ => false,
        }
}

/// A finished sally port of his own side that this company would use.
fn own_port(world: &World, field: &Field, band: &Band, id: u64) -> Option<u64> {
    let b = get::<Building>(world, id).filter(|b| b.kind == BuildingKind::Postern)?;
    let owner = get::<Owner>(world, id)?.0;
    (admits(b, band.kind) && owner == band.owner && field.team(owner) == band.team).then_some(id)
}

fn keep_of(world: &mut World, player: u64) -> Option<(u64, Building)> {
    let mut all = world.query::<(&GameId, &Owner, &Building)>();
    all.iter(world).filter(|(_, o, b)| o.0 == player && b.kind == BuildingKind::Keep && b.standing()).map(|(id, _, b)| (id.0, *b)).min_by_key(|k| k.0)
}

fn house(world: &mut World, men: &[Man], host: u64, at: V2) {
    for m in men {
        world.entity_mut(m.entity).insert(Housed { host });
        if let Some(mut body) = world.get_mut::<Body>(m.entity) {
            (body.pos, body.layer) = (at, Layer::Ground);
        }
    }
}

/// Into the passage at one end. They are out of everybody's sight and reach, and
/// out of their own lord's, until they have walked the length of it.
fn go_under(world: &mut World, band: &Band, men: &[Man], port: u64, inward: bool) {
    let (Some((_, keep)), Some(b)) = (keep_of(world, band.owner), get::<Building>(world, port).copied()) else { return };
    let secs = fortress::passage_secs(dist(keep.centre(), b.centre()), company_def(band.kind).speed);
    let tick = world.resource::<Tick>().0;
    let until = tick + (secs * TICKS_PER_SECOND as i64).to_num::<u64>();
    house(world, men, port, b.centre());
    if let Some(e) = entity(world, port) {
        world.entity_mut(e).insert(Passage { company: band.id, began: tick, until, inward, from: band.anchor });
    }
}

/// On their way, and out at the other end once they have walked it.
fn under_ground(world: &mut World, field: &Field, band: &Band, men: &[Man], port: u64) {
    let (Some(p), Some(b)) = (get::<Passage>(world, port).copied(), get::<Building>(world, port).copied()) else { return };
    let tick = world.resource::<Tick>().0;
    if tick < p.until {
        if let Some(mut r) = world.get_mut::<Route>(band.entity) {
            *r = Route { anchor: p.from, heading: r.heading, ..Route::default() };
        }
        return;
    }
    if let Some(e) = entity(world, port) {
        world.entity_mut(e).remove::<Passage>();
    }
    let stays = band.order.task == Task::Occupy && band.order.subject == port;
    let keep = if p.inward { keep_of(world, band.owner) } else { None };
    let room = |(id, keep): &(u64, Building)| {
        let mut within: Vec<u64> = field.men.iter().filter(|m| m.host == *id && m.company != 0).map(|m| m.company).collect();
        within.sort_unstable();
        within.dedup();
        within.len() < usize::from(keep.def().garrison)
    };
    // Whoever does not stay in the Keep leaves by the nearer door, in file.
    let heading = b.facing * (saladin_sim::formation::HEADINGS as u8 / 4);
    let (host, there, room) = keep.map_or((port, b, false), |k| (k.0, k.1, room(&k)));
    house(world, men, host, there.centre());
    let out = if room { there.centre() } else { door_of(world, &there, band).unwrap_or(there.centre()) };
    if let Some(mut r) = world.get_mut::<Route>(band.entity) {
        *r = Route { anchor: out, heading, ..Route::default() };
    }
    if stays && let Some(mut orders) = world.get_mut::<Orders>(band.entity) {
        orders.now = if room {
            Order { subject: host, at: out, issued: tick, ..band.order }
        } else if orders.queue.is_empty() {
            Order::stand(out, heading, tick)
        } else {
            orders.queue.remove(0)
        };
    }
    // Their commander came through with them.
    let mut lords = world.query::<(&Commander, &mut Body)>();
    for (_, mut body) in lords.iter_mut(world).filter(|(c, _)| c.with == band.id && c.fate == Fate::Free) {
        (body.pos, body.layer) = (out, Layer::Ground);
    }
}

fn step_out(world: &mut World, band: &Band, men: &[Man], host: u64) {
    let Some(b) = get::<Building>(world, host).copied() else { return };
    let Some(door) = door_of(world, &b, band) else { return };
    // Those who stayed outside have closed ranks meanwhile, so whoever comes out
    // falls in behind them.
    let (outside, within): (Vec<&Man>, Vec<&Man>) = men.iter().partition(|m| m.host == 0);
    for (slot, m) in outside.iter().chain(&within).enumerate() {
        if let Some(mut s) = world.get_mut::<Soldier>(m.entity) {
            s.slot = slot as u8;
        }
    }
    if outside.is_empty() {
        if let Some(mut r) = world.get_mut::<Route>(band.entity) {
            // Whatever way was laid before did not start at this door.
            *r = Route { anchor: door, heading: r.heading, ..Route::default() };
        }
    }
    for m in men.iter().filter(|m| m.host == host).take(ABREAST) {
        world.entity_mut(m.entity).remove::<Housed>();
        if let Some(mut body) = world.get_mut::<Body>(m.entity) {
            (body.pos, body.layer) = (door, Layer::Ground);
        }
    }
}

/// The side of a building that faces home, so nobody leaves a tower by the
/// ditch; the hatch of a sally port, wherever it looks.
fn door_of(world: &mut World, b: &Building, band: &Band) -> Option<V2> {
    let mut all = world.query::<(&Owner, &Building)>();
    let home = all
        .iter(world)
        .filter(|(o, k)| o.0 == band.owner && k.kind == BuildingKind::Keep)
        .map(|(_, k)| k.centre())
        .next()
        .unwrap_or(band.order.at);
    let (x, y) = STAIR_FOOT[usize::from(b.facing % 4)];
    let toward = if b.kind == BuildingKind::Postern { b.at.step(x, y).centre() } else { home };
    let (map, works) = (world.resource::<Map>(), world.resource::<Works>());
    saladin_sim::placement::border(b.kind, b.at, b.facing)
        .into_iter()
        .filter(|&t| {
            map.point_clear(Domain::Land, t.centre()) && works.may_stand(band.team, t, Layer::Ground, false)
        })
        .min_by_key(|t| (dist2(t.centre(), toward), *t))
        .map(Tile::centre)
}

/// Once a second: pitch burns men, fire eats wood and leaps in dry country.
fn fire(world: &mut World) {
    let tick = world.resource::<Tick>().0;
    let mut all = world.query::<(&GameId, &Building, &Burning, &Health)>();
    let mut burning: Vec<(u64, Building, u64, i32)> =
        all.iter(world).map(|(id, b, f, h)| (id.0, *b, f.until, h.max)).collect();
    burning.sort_unstable_by_key(|b| b.0);
    let map = world.resource::<Map>().clone();
    for (id, b, until, max) in burning {
        let trench = b.kind == BuildingKind::PitchTrench;
        if tick >= until {
            put_out(world, id, trench);
            continue;
        }
        let rain = map.tile(b.at).rain;
        // Rain turns pitch to mud.
        let heat = if rain > fx!("0.7") { PITCH_BURN / 2 } else { PITCH_BURN };
        if trench {
            for m in on_piece(world, &b, false) {
                hurt(world, m, 0, heat);
            }
        } else if let Some(secs) = fortress::burn_secs(b.kind) {
            for m in on_piece(world, &b, true) {
                hurt(world, m, 0, heat / 3);
            }
            super::siege::batter(world, id, (max / secs).max(1));
            if helpers(world, id, &b) >= BUCKETS
                && let Some(mut f) = get_mut::<Burning>(world, id)
            {
                f.until = f.until.saturating_sub(QUENCH);
            }
        }
        let reach = if trench { 1 } else { fortress::FIRE_REACH };
        for t in b
            .tiles()
            .flat_map(|t| (-reach..=reach).flat_map(move |y| (-reach..=reach).map(move |x| t.step(x, y))))
        {
            let Some(c) = world.resource::<Works>().cell(t).copied().filter(|c| c.id != id) else { continue };
            // A lit trench runs its whole length; a burning house only may catch the next.
            let catches = c.state == BuildState::Standing
                && if trench {
                    c.kind == b.kind
                } else {
                    let roll = saladin_sim::hash2_u32(t.tx, t.ty, (tick ^ id) as u32) % 1000;
                    fortress::catches(c.kind, rain) && roll < FIRE_LEAPS
                };
            if catches && let Some(e) = entity(world, c.id) {
                world.entity_mut(e).insert_if_new(Burning { until: until.max(tick + 10 * TICKS_PER_SECOND) });
            }
        }
    }
}

fn helpers(world: &World, id: u64, b: &Building) -> usize {
    let field = world.resource::<Field>();
    let team = get::<Owner>(world, id).map_or(works::NEUTRAL, |o| field.team(o.0));
    field.near(b.centre(), HAND + b.girth()).filter(|m| m.host == 0 && m.team == team && within(b, m.pos, HAND)).count()
}

/// A burnt trench wants filling again: it goes back on the builders' list at the
/// price of the pitch.
fn put_out(world: &mut World, id: u64, trench: bool) {
    let Some(e) = entity(world, id) else { return };
    world.entity_mut(e).remove::<Burning>();
    if trench && let Some(mut b) = world.get_mut::<Building>(e) {
        b.state = BuildState::Blueprint;
        world.entity_mut(e).insert(Raising { done: Fx::ZERO, paid: Goods::NONE, batch: id, turn: 1 });
    }
}

fn on_piece(world: &World, b: &Building, above: bool) -> Vec<u64> {
    let layer = if above { Layer::Walkway } else { Layer::Ground };
    let mut hit: Vec<u64> = world
        .resource::<Field>()
        .near(b.centre(), b.girth())
        .filter(|m| m.host == 0 && m.layer == layer && within(b, m.pos, Fx::ZERO))
        .map(|m| m.id)
        .collect();
    hit.sort_unstable();
    hit
}

/// Wound a man. `by` is the company that did it, or zero. The fighting deals it
/// out this same tick and buries whom it kills.
pub(super) fn hurt(world: &mut World, man: u64, by: u64, hp: i32) {
    world.resource_mut::<super::Wounds>().0.push(super::Wound { to: man, by, hurt: hp });
}

/// Bring a piece down. Masonry leaves a heap that is slow to cross and easy to
/// climb; everything else is simply gone.
pub(super) fn fall(world: &mut World, id: u64) {
    let (Some(e), Some(b)) = (entity(world, id), get::<Building>(world, id).copied()) else { return };
    let mut housed = world.query::<(&GameId, Entity, &Housed)>();
    let mut inside: Vec<(u64, Entity)> =
        housed.iter(world).filter(|(.., h)| h.host == id).map(|(i, e, _)| (i.0, e)).collect();
    inside.sort_unstable_by_key(|i| i.0);
    for (man, e) in &inside {
        let share = world.get::<Health>(*e).map_or(0, |h| h.max / FALL_SHARE);
        hurt(world, *man, 0, share);
    }
    if !(joins_walls(b.kind) || b.kind == BuildingKind::Wall) {
        raze(world, id);
        return;
    }
    let owner = get::<Owner>(world, id).map_or(0, |o| o.0);
    turn_out(world, id);
    world
        .entity_mut(e)
        .remove::<(Gate, Raising, Burning, Mine, Ladder, Struck)>()
        .insert((Building { state: BuildState::Rubble, ..b }, Health { hp: 1, max: 1 }));
    world.resource_mut::<Chronicle>().0.push(Event::Razed { building: id, owner });
    Works::rebuild(world);
}

/// Clear a heap of stones or fill a ditch, leaving bare ground.
pub(super) fn clear(world: &mut World, id: u64) {
    despawn(world, id);
    Works::rebuild(world);
}
