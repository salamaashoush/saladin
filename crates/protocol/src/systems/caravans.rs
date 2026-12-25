use super::march::{Joints, Paths};
use super::sites::{Band, Lay};
use crate::*;
use saladin_sim::formation::heading_of;
use saladin_sim::structures::Footing;
use saladin_sim::{
    Boon, BuildingKind, Domain, Fx, Good, Goods, Ground, Layer, SiteKind, Spot, Tile, dist2, fx, step_toward,
};

const EVERY: u64 = 90 * TICKS_PER_SECOND;
const SPEED: Fx = fx!("1.8");
/// Gold a caravan brings to a market, and to a bare Keep that has none.
const LOAD: i32 = 60;
const LOAD_BARE: i32 = 30;
/// A company this near stops the camels; guards this near keep it off them.
const RAID_REACH: Fx = fx!("4");
const GUARD_REACH: Fx = fx!("8");
/// Guards hold off up to this many times their own strength.
const GUARD_WORTH: i64 = 2;
/// A caravan has arrived this far from the walls it makes for.
const HOME_REACH: Fx = fx!("2");
const ROUTE_BUDGET: usize = 24_000;
const ROAD: Fx = fx!("1.7");

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(
        walk.after(SimSet::March).before(super::outcome::call_roll).run_if(super::running),
    );
    schedule.add_systems(trade.in_set(SimSet::Campaign).after(super::sites::hold));
}

/// Raids, arrivals and departures, once a second.
pub(super) fn trade(world: &mut World) {
    if !world.resource::<Match>().rules.has(Rules::CAMPAIGN) {
        return;
    }
    let lay = Lay::read(world);
    let mut all: Vec<(u64, u64, Caravan, V2)> = world
        .query::<(&GameId, &Owner, &Caravan, &Body)>()
        .iter(world)
        .map(|(id, o, c, b)| (id.0, o.0, c.clone(), b.pos))
        .collect();
    all.sort_unstable_by_key(|c| c.0);
    for (id, owner, caravan, at) in all {
        if let Some(by) = raider(&lay, owner, at) {
            // A third is lost in the scramble.
            let loot = caravan.load.share(2, 3);
            if let Some(mut t) = get_mut::<Treasury>(world, by.owner) {
                t.0.add_all(&loot);
            }
            despawn(world, id);
            let gold = loot.get(Good::Gold);
            world.resource_mut::<Chronicle>().0.push(Event::CaravanTaken { owner, by: by.owner, at, gold });
            continue;
        }
        let goal = place(world, &lay, owner, caravan.to);
        let home = goal.is_some_and(|g| {
            let reach = arrival(&lay, caravan.to);
            dist2(world.resource::<Map>().halt(at, g), at) <= reach * reach
        });
        if home {
            if let Some(mut t) = get_mut::<Treasury>(world, owner) {
                t.0.add_all(&caravan.load);
            }
            despawn(world, id);
            let gold = caravan.load.get(Good::Gold);
            world.resource_mut::<Chronicle>().0.push(Event::CaravanHome { owner, gold });
            continue;
        }
        // The market burned, or somebody built across the road.
        let lost = goal.is_none() || usize::from(caravan.next) >= caravan.route.len();
        if lost || blocked(world, lay.team(owner), &caravan, at) {
            match destination(&lay, owner).and_then(|(to, goal, _)| Some((to, road(world, lay.team(owner), at, goal, arrival(&lay, to))?))) {
                Some((to, route)) => {
                    let mut c = get_mut::<Caravan>(world, id).expect("listed above");
                    (c.to, c.route, c.next) = (to, route, 0);
                }
                None if goal.is_none() => despawn(world, id),
                None => {}
            }
        }
    }
    for &(khan, owner, site) in lay.sites.iter().filter(|s| s.2.kind == SiteKind::Khan && s.1 != 0) {
        let ready = site.linked && site.claimant == 0 && lay.tick >= site.settled_at;
        if ready && (lay.tick - site.settled_at).is_multiple_of(EVERY) {
            send(world, &lay, khan, owner, site.at.centre());
        }
    }
}

fn send(world: &mut World, lay: &Lay, khan: u64, owner: u64, from: V2) {
    let Some((to, goal, mut gold)) = destination(lay, owner) else { return };
    let map = world.resource::<Map>().clone();
    let from = map.nearest_open(Domain::Land, map.halt(goal, from), 9).unwrap_or(from);
    let compact = get::<Council>(world, owner)
        .zip(get::<Realm>(world, owner))
        .is_some_and(|(c, r)| c.has(r.faction, Boon::ItalianCompact));
    if compact {
        gold = gold * 3 / 2;
    }
    let Some(route) = road(world, lay.team(owner), from, goal, arrival(lay, to)) else { return };
    let heading = route.first().map_or(0, |p| heading_of(p.sub(from)));
    let load = Goods::of(&[(Good::Gold, gold)]);
    let caravan = spawn(world, (Owner(owner), Caravan { from: khan, to, load, route, next: 0 }, Body::at(from, heading)));
    world.resource_mut::<Chronicle>().0.push(Event::CaravanSent { caravan, owner });
}

/// The strongest hostile company close enough, unless guards stand in its way.
fn raider(lay: &Lay, owner: u64, at: V2) -> Option<Band> {
    let team = lay.team(owner);
    let foes = |b: &&Band| b.team != team && b.team != works::NEUTRAL;
    let first = lay.near(at, RAID_REACH).filter(foes).max_by_key(|b| (b.strength, std::cmp::Reverse(b.id)))?;
    let against: Fx = lay.near(at, GUARD_REACH).filter(foes).map(|b| b.strength).sum();
    (lay.strength_near(team, at, GUARD_REACH) * GUARD_WORTH < against).then_some(*first)
}

/// Where a realm's caravans go now, and what they are worth there.
fn destination(lay: &Lay, owner: u64) -> Option<(u64, V2, i32)> {
    let seat = lay.side(owner)?.seat?;
    let market = lay
        .posts
        .iter()
        .filter(|p| p.owner == owner && p.kind == BuildingKind::Market)
        .min_by_key(|p| (dist2(p.at, seat.at), p.id));
    Some(market.map_or((seat.id, seat.at, LOAD_BARE), |m| (m.id, m.at, LOAD)))
}

fn place(world: &World, lay: &Lay, owner: u64, to: u64) -> Option<V2> {
    let post = lay.posts.iter().find(|p| p.id == to && p.owner == owner).map(|p| p.at);
    post.or_else(|| lay.sites.iter().find(|s| s.0 == to && s.1 == owner).map(|s| s.2.at.centre()))
        .filter(|_| entity(world, to).is_some())
}

/// How near the middle of the place a caravan makes for it has arrived.
fn arrival(lay: &Lay, to: u64) -> Fx {
    let walls = lay.posts.iter().find(|p| p.id == to).map_or(Fx::ZERO, |p| saladin_sim::placement::half(p.kind));
    HOME_REACH + walls
}

/// Camels need a gap or a friendly gate.
fn passes(works: &Works, team: u8, t: Tile) -> bool {
    works.may_stand(team, t, Layer::Ground, false)
        || works.cell(t).is_some_and(|c| {
            c.team == team && matches!(c.footing(), Footing::Gate(_))
        })
}

fn blocked(world: &World, team: u8, c: &Caravan, at: V2) -> bool {
    let Some(&next) = c.route.get(usize::from(c.next)) else { return false };
    let works = world.resource::<Works>();
    let here = Tile::under(at);
    let ahead = step_toward(at, next, SPEED * 2, fx!("0.001")).pos;
    !saladin_sim::pathfinding::clear_straight_line(
        &|x, y| Tile::new(x, y) == here || passes(works, team, Tile::new(x, y)),
        at,
        ahead,
    )
}

/// The country as a driver of camels sees it.
struct Country<'a> {
    joints: &'a Joints,
    map: &'a GameMap,
    works: &'a Works,
    team: u8,
    from: Tile,
}

impl Ground for Country<'_> {
    fn size(&self) -> i32 {
        self.map.size()
    }

    fn open(&self, t: Tile, layer: Layer) -> bool {
        layer == Layer::Ground && (t == self.from || (self.map.passable(Domain::Land, t) && passes(self.works, self.team, t)))
    }

    /// Laden camels go twice as far to stay on a road. Even a road costs as much
    /// as the search hopes for, or it would hurry past every one that bends.
    fn cost(&self, t: Tile, _: Layer) -> Fx {
        let built = self.works.cell(t).is_some_and(|c| c.kind == BuildingKind::Road);
        if built || self.map.contains(t) && self.map.tile(t).road { ROAD } else { self.map.move_cost(Domain::Land, t) * ROAD * 2 }
    }

    fn clear(&self, a: V2, b: V2, layer: Layer) -> bool {
        self.map.segment_clear(Domain::Land, a, b)
            && saladin_sim::pathfinding::clear_straight_line(&|x, y| self.open(Tile::new(x, y), layer), a, b)
    }

    fn direct(&self, _: V2, _: V2) -> bool {
        false
    }

    fn joined(&self, a: Tile, b: Tile, _: Layer) -> bool {
        self.joints.joined(self.map, Domain::Land, a, b)
    }
}

/// The way drivers take: along roads wherever one goes roughly the right way.
/// The last point is on open ground beside the goal.
fn road(world: &mut World, team: u8, from: V2, goal: V2, reach: Fx) -> Option<Vec<V2>> {
    let map = world.resource::<Map>().clone();
    let goal = map.halt(from, goal);
    let mut paths = std::mem::take(&mut *world.resource_mut::<Paths>());
    let joints = world.resource::<Joints>();
    let country = Country { joints, map: &map, works: world.resource::<Works>(), team, from: Tile::under(from) };
    let span = reach.to_num::<i32>();
    let to = (-span..=span)
        .flat_map(|dy| (-span..=span).map(move |dx| Tile::under(goal).step(dx, dy)))
        .filter(|&t| country.open(t, Layer::Ground) && map.point_clear(Domain::Land, t.centre()))
        .filter(|t| map.connected(Domain::Land, from, t.centre()) && dist2(t.centre(), goal) <= reach * reach)
        .min_by_key(|t| (dist2(t.centre(), from), *t));
    let way = to.map(|t| paths.over(joints, &country, Domain::Land, Spot::ground(from), Spot::ground(t.centre()), ROUTE_BUDGET));
    world.insert_resource(paths);
    way.filter(|w| w.whole).map(|w| w.points[1..].iter().map(|p| p.at).collect())
}

fn walk(map: Option<Res<Map>>, works: Res<Works>, realms: Query<(&GameId, &Realm)>, mut all: Query<(&mut Caravan, &mut Body, &Owner)>) {
    let Some(map) = map else { return };
    for (mut c, mut b, o) in &mut all {
        let Some(&goal) = c.route.get(usize::from(c.next)) else { continue };
        let next = step_toward(b.pos, goal, SPEED / TICKS_PER_SECOND as i64, fx!("0.001"));
        let team = realms.iter().find(|(id, _)| id.0 == o.0).map_or(works::NEUTRAL, |(_, r)| r.team);
        let to = Tile::under(next.pos);
        let free = to == Tile::under(b.pos) || passes(&works, team, to);
        if !free || !map.point_clear(Domain::Land, next.pos) {
            continue;
        }
        let way = goal.sub(b.pos);
        if way != V2::ZERO {
            b.heading = heading_of(way);
        }
        b.pos = next.pos;
        if next.arrived {
            c.next += 1;
        }
    }
}
