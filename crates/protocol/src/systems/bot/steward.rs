//! Keeps the house: bread, hands, buildings, soldiers and coin.

use super::Desk;
use super::eyes::{FRESH, HOME, foes_near, weigh};
use super::hand::{Hand, Own, Piece};
use super::strategist::{force, pct};
use crate::*;
use saladin_sim::companies::{Role, hire_cap, hire_pay};
use saladin_sim::mind::{Goal, Seen};
use saladin_sim::placement::Site as Plot;
use saladin_sim::planner::castle::{self, Piece as Lot};
use saladin_sim::planner::odds::{Band, points, power};
use saladin_sim::planner::town::{self, KINDS, Labour, State, Town};
use saladin_sim::sight::Memory;
use saladin_sim::fortress::STAIR_FOOT;
use saladin_sim::placement::border;
use saladin_sim::structures::{Footing, Pen};
use saladin_sim::{
    BuildState, BuildingKind, CompanyKind, Domain, Fx, Good, Goods, Grant, NodeKind, Persona, Ration, SiteKind, Tax, Tile, V2, Wait,
    company_def, dist2, fx, structure_def,
};

const SECOND: u64 = TICKS_PER_SECOND;
/// Tiles between two links of a chain, a little under what the law allows.
const CHAIN: Fx = fx!("64");
/// Ticks before it asks again for a place that could not be found.
pub const SULK: u64 = 60 * SECOND;
/// Ticks the people stay in at most.
const SHUT_IN: u64 = 40 * SECOND;
/// Mood below which nobody new comes to live in a town.
const CONTENT: i32 = 50;
/// Tiles from the Keep within which a deposit is its own.
const LAND: i32 = 45;
/// Lots it compares before it breaks ground.
const CHOICES: usize = 6;

/// Its own plot as the mason's rules see it. Whatever is drawn already counts.
pub struct Ours<'a> {
    pub works: &'a Works,
    pub ground: &'a saladin_sim::planner::Ground,
    pub player: u64,
    pub standing: [u8; KINDS],
    pub anchors: Vec<V2>,
}

impl<'a> Ours<'a> {
    pub fn new(works: &'a Works, ground: &'a saladin_sim::planner::Ground, h: &Hand) -> Ours<'a> {
        let mut standing = [0u8; KINDS];
        let mut anchors = Vec::new();
        for p in h.buildings.iter().filter(|p| p.b.standing()) {
            let n = &mut standing[p.b.kind as usize];
            *n = n.saturating_add(1);
            if p.b.def().pen == Pen::Single {
                anchors.push(p.b.centre());
            }
        }
        Ours { works, ground, player: h.player, standing, anchors }
    }
}

impl Plot for Ours<'_> {
    fn piece(&self, t: Tile) -> Option<(BuildingKind, bool)> {
        if let Some(c) = self.works.cell(t) {
            return Some((c.kind, c.owner == self.player));
        }
        // Not yet built, but promised.
        self.works.plan(self.player, t).map(|_| (BuildingKind::House, true))
    }
    fn deposit(&self, t: Tile) -> Option<NodeKind> {
        self.ground.deposit(t)
    }
    fn has(&self, kind: BuildingKind) -> bool {
        self.standing[kind as usize] > 0
    }
    fn anchors(&self) -> &[V2] {
        &self.anchors
    }
}

/// Goods promised to what is being built already.
pub fn promised(world: &World, h: &Hand) -> Goods {
    let mut out = Goods::NONE;
    for p in h.buildings.iter().filter(|p| p.rising) {
        let owed = left(world, p).0;
        Good::ALL.iter().for_each(|&g| out.add(g, owed.get(g)));
    }
    out
}

/// Goods still to be carried to a site, and the labour it still takes.
fn left(world: &World, p: &Piece) -> (Goods, Fx) {
    let (mut goods, labour) = match p.b.state {
        BuildState::Standing => saladin_sim::labour::work_to_raise(p.b.kind, p.b.level + 1),
        _ => saladin_sim::labour::work_of(p.b.kind, p.b.level),
    };
    let Some(r) = get::<Raising>(world, p.id) else { return (goods, labour) };
    for &g in Good::ALL {
        goods.0[g as usize] = (goods.get(g) - r.paid.get(g)).max(0);
    }
    (goods, (labour - r.done).max(Fx::ZERO))
}

/// Builders a site is worth: enough to see it done in a minute or two, as far as
/// they do not stand in each other's way.
fn crew(world: &World, p: &Piece) -> i32 {
    let (goods, labour) = left(world, p);
    let carried: i32 = Good::ALL.iter().map(|&g| goods.get(g)).sum();
    ((carried * 2 + labour.to_num::<i32>()) / 90).clamp(2, i32::from(saladin_sim::labour::elbow_room(p.b.kind)))
}

fn less(a: &Goods, b: &Goods) -> Goods {
    let mut out = *a;
    for &g in Good::ALL {
        out.add(g, -b.get(g));
    }
    out
}

/// `whole` when nobody else rules the realm; `given` is what he looks after.
pub fn keep_house(world: &mut World, desk: &mut Desk, h: &Hand, mind: &mut Mind, whole: bool, given: Deputies) {
    // Without a Keep the town lives on round his City or his camps.
    if h.keep.is_none() && !h.buildings.iter().any(|p| p.b.def().store) {
        if given.town {
            shift(world, desk, h);
        }
        return;
    }
    let promised = promised(world, h);
    let free = less(&h.stock, &promised);
    let plain = |p: &&Piece| p.b.def().pen == Pen::Single;
    let mut have = [0u8; KINDS];
    let mut standing = [0u8; KINDS];
    let mut beds = 0;
    for p in &h.buildings {
        have[p.b.kind as usize] = have[p.b.kind as usize].saturating_add(1);
        beds += saladin_sim::labour::beds(p.b.kind, p.b.level);
        if p.b.standing() {
            standing[p.b.kind as usize] = standing[p.b.kind as usize].saturating_add(1);
        }
    }
    let deposits = deposits(world, h);
    let near = |k: NodeKind| deposits.iter().filter(|(n, _)| *n == k).count() as i32;
    let room: i32 = h
        .buildings
        .iter()
        .filter(|p| p.b.standing() && p.b.def().store)
        .map(|p| if p.b.kind == BuildingKind::Keep { 300 + 100 * i32::from(p.b.level) } else { 250 })
        .sum();
    let bread = h.has(Good::Food) + h.has(Good::Flour) + h.has(Good::Grain);
    let idle = idle_hands(world, h);
    let mut cities = mind.wits.holdings.iter().filter(|s| s.kind == SiteKind::City);
    let isle = h.rules.has(saladin_sim::Rules::CAMPAIGN) && cities.any(|s| h.overseas(s.at.centre(), h.seat));
    let strait = !mind.wits.rivals.is_empty() && mind.wits.rivals.iter().all(|r| h.overseas(r.seat.centre(), h.seat));
    if !given.town {
        if !ships(world, desk, h, mind, &free, isle || strait) {
            muster(world, desk, h, mind, &free);
        }
        honours(desk, h);
        return;
    }
    let groves = groves(world, desk, h);
    let state = State {
        side: h.side,
        persona: h.persona,
        have,
        standing,
        heads: h.heads,
        led: h.bands.len() as i32,
        beds,
        keep_level: h.keep.map_or(1, |k| k.1.level),
        stone: near(NodeKind::Stone) > 0,
        iron: near(NodeKind::Iron) > 0,
        arms: h.has(Good::Arms) + if standing[BuildingKind::Smithy as usize] > 0 { h.has(Good::Iron) } else { 0 },
        bread,
        flour: h.has(Good::Flour),
        pitch: near(NodeKind::Pitch) > 0,
        herds: near(NodeKind::Herd),
        fish: near(NodeKind::Fish),
        stream: water_near(world, h.keep.map_or(Tile::under(h.seat), |k| k.1.at)),
        felled: groves.is_some(),
        crammed: h.has(Good::Wood).max(h.has(Good::Stone)) * 10 > room * 8,
        idle: idle.iter().map(|i| i.0).sum(),
        secs: h.secs(),
        isle,
        strait,
        arts: h.skill.arts,
    };
    let pressed = points(&foes_near(h, mind, h.seat, fx!("24"), FRESH)) >= 1;
    if !pressed {
        forsake(world, desk, h, mind);
    }
    let sites = h.buildings.iter().filter(plain).filter(|p| p.rising).count() as i32;
    let wants = town::wants(&state);
    let mut short = [0i32; saladin_sim::goods::GOODS];

    // The Keep itself comes first once the town can carry it: it is what lets
    // him lead a larger host.
    let taller = h.keep.filter(|(id, k)| k.level < k.def().levels && !h.buildings.iter().any(|p| p.id == *id && p.rising));
    let guard: Fx = h.bands.iter().filter(|b| !b.broken).map(Own::points).sum();
    // Banners he cannot fill yet are no use to a lord who stands there alone.
    let grown = |level: u8| h.heads >= 12 + 8 * i32::from(level - 1) && standing[BuildingKind::Barracks as usize] > 0 && guard >= fx!("2.5");
    let taller = taller.filter(|(_, k)| grown(k.level));
    let price = taller.map_or(Goods::NONE, |(_, k)| saladin_sim::labour::work_to_raise(BuildingKind::Keep, k.level + 1).0);
    let mut free = free;
    if let Some((building, _)) = taller.filter(|_| !pressed) {
        if free.covers(&price) {
            desk.orders.push(PlayerCommand::Upgrade { building });
            free = less(&free, &price);
        } else {
            for &g in Good::ALL {
                short[g as usize] += (price.get(g) - free.get(g)).max(0);
            }
        }
    }
    // A chain to the City is worth more than one more house.
    if !pressed && camps(world, desk, h, mind, &free) {
        let price = structure_def(BuildingKind::Camp).price;
        for &g in Good::ALL {
            short[g as usize] += (price.get(g) - free.get(g)).max(0);
        }
        free = less(&free, &price);
    }
    if !pressed && taller.is_none() {
        improve(desk, h, &mut free, &mut short);
    }
    let most = 2 + h.heads / 12;
    if sites < most && !pressed {
        // Whatever the first wish lacks is saved for it.
        let mut saving = [false; saladin_sim::goods::GOODS];
        if taller.is_some() {
            saving[Good::Stone as usize] = free.get(Good::Stone) < price.get(Good::Stone) + 60;
            saving[Good::Wood as usize] = free.get(Good::Stone) * 4 >= price.get(Good::Stone) * 3 && beds > h.heads + 2;
        }
        for kind in wants {
            let price = structure_def(kind).price;
            let sore = mind.wits.town.refused.iter().any(|&(k, t)| k == kind as u8 && h.tick < t + SULK);
            if sore || Good::ALL.iter().any(|&g| saving[g as usize] && price.get(g) > 0) {
                continue;
            }
            if let Some((g, n)) = free.lacking(&price) {
                saving[g as usize] = true;
                short[g as usize] += n;
                continue;
            }
            let out = groves.as_deref().filter(|_| kind == BuildingKind::Store);
            if let Some(at) = lot(world, desk, h, mind, kind, out.unwrap_or(&deposits), out.is_some()) {
                desk.orders.push(PlayerCommand::Build { kind, at, facing: 0 });
            } else {
                mind.wits.town.refused.retain(|r| r.0 != kind as u8);
                mind.wits.town.refused.push((kind as u8, h.tick));
            }
            break;
        }
    }
    let shops: i32 = h.buildings.iter().filter(|p| p.b.standing() && p.b.def().recipe.is_some()).count() as i32;
    let walls = h.buildings.iter().filter(|p| p.rising && p.b.def().pen == Pen::Line).count() as i32;
    if h.secs() > 180 && (h.ch.stone >= 60 || mind.wits.town.drawn > 0) {
        short[Good::Stone as usize] += (i32::from(h.ch.stone) * 2 - free.get(Good::Stone)).max(0);
    }
    if h.has(Good::Gold) < 120 {
        short[Good::Gold as usize] += 120 - h.has(Good::Gold);
    }
    if standing[BuildingKind::Smithy as usize] > 0 && h.has(Good::Arms) + h.has(Good::Iron) < 40 {
        short[Good::Iron as usize] += 40;
    }
    // Camps are far from the stores, and everything is carried there by hand.
    let mut trek = 0;
    for p in h.buildings.iter().filter(|p| p.b.kind == BuildingKind::Camp && p.rising) {
        trek += 3;
        if get::<Raising>(world, p.id).is_some_and(|r| r.turn > 0) {
            desk.orders.push(PlayerCommand::Prioritise { building: p.id, first: true });
        }
    }
    // It takes a dozen men for a quarter of an hour, and nothing small should
    // stand waiting until it is done.
    if h.buildings.iter().any(|p| p.rising && p.b.kind == BuildingKind::GreatWork) {
        let small = h.buildings.iter().filter(plain).filter(|p| p.rising && p.b.kind != BuildingKind::GreatWork);
        for p in small.filter(|p| get::<Raising>(world, p.id).is_some_and(|r| r.turn > 0)) {
            desk.orders.push(PlayerCommand::Prioritise { building: p.id, first: true });
        }
    }
    let crews: i32 = h.buildings.iter().filter(plain).filter(|p| p.rising).map(|p| crew(world, p)).sum();
    let mut shares = town::labour(&Labour {
        heads: h.heads,
        farms: i32::from(standing[BuildingKind::Farm as usize] + standing[BuildingKind::Fishery as usize]),
        shops,
        builders: crews + trek * 2 + ((walls + 11) / 12).min(4) * 2,
        short,
        stock: free,
        hungry: bread < 40 + h.heads * 3,
    });
    town::shift_idle(&mut shares, &idle);
    let off: i32 = shares.iter().zip(h.policy.labour).map(|(a, b)| (i32::from(*a) - i32::from(b)).abs()).sum();
    if off >= 2 + h.heads / 10 {
        desk.orders.push(PlayerCommand::SetLabour { shares });
    }
    policy(desk, h, bread, beds);
    alarm(desk, h, mind);
    if given.muster {
        if !ships(world, desk, h, mind, &free, isle || strait) {
            muster(world, desk, h, mind, &free);
        }
        honours(desk, h);
    }
    feast(world, desk, h);
    trade(desk, h, mind, &short);
    if whole {
        grants(world, desk, h, mind);
    }
}

/// A site nobody can walk to is given up, or it would keep a crew waiting for good.
fn forsake(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    let ledger = crate::systems::ledger(world, h.player);
    let lost = ledger.held_up.iter().filter(|(_, why)| *why == Wait::NoWay).filter_map(|&(id, _)| {
        h.buildings.iter().find(|p| p.id == id && p.b.state == BuildState::Blueprint && p.b.def().pen == Pen::Single)
    });
    let lost: Vec<&Piece> = lost.collect();
    for p in &lost {
        mind.wits.town.refused.retain(|r| r.0 != p.b.kind as u8);
        mind.wits.town.refused.push((p.b.kind as u8, h.tick));
    }
    if !lost.is_empty() {
        desk.orders.push(PlayerCommand::Demolish { buildings: lost.iter().map(|p| p.id).collect() });
    }
}

/// For each calling, how many stand about with nothing to do in it and how many
/// are at work. Those who hide from the enemy are not idle.
fn idle_hands(world: &World, h: &Hand) -> [(i32, i32); saladin_sim::labour::CALLINGS] {
    let mut out = [(0, 0); saladin_sim::labour::CALLINGS];
    let Some(mut all) = world.try_query::<(&Owner, &Settler)>() else { return out };
    for (_, s) in all.iter(world).filter(|(o, _)| o.0 == h.player) {
        let of = &mut out[s.calling as usize];
        if s.wait.is_some_and(|w| w != Wait::Enemy) { of.0 += 1 } else { of.1 += 1 }
    }
    out
}

/// Ships enough to bring the host over in a few trips, and others to see them safe.
/// True while the next one is being saved for.
fn ships(world: &World, desk: &mut Desk, h: &Hand, mind: &Mind, free: &Goods, wanted: bool) -> bool {
    let yards: Vec<(usize, u64)> =
        h.standing(BuildingKind::Harbour).map(|p| (get::<Yard>(world, p.id).map_or(0, |y| y.queue.len()), p.id)).collect();
    let Some(&(queue, at)) = yards.iter().min().filter(|y| wanted && y.0 == 0) else { return false };
    let most = if h.skill.arts == 0 { 2 } else { 1 + h.bands.len().div_ceil(2) }.min(4);
    let guard = super::fleet::wanted(h, mind);
    let open = super::fleet::open_sea(h, mind);
    let kind = match (h.hulls.len(), h.fleet.len()) {
        (carriers, fighters) if carriers < most && (carriers < 2 && (carriers == 0 || open) || fighters >= guard) => CompanyKind::Barge,
        (_, fighters) if fighters < guard => super::fleet::next(h),
        _ => return false,
    };
    if free.covers(&company_def(kind).price) {
        desk.orders.push(PlayerCommand::Raise { at, kind, count: 1 });
        return false;
    }
    queue == 0 && h.hulls.is_empty()
}

pub fn deposits(world: &mut World, h: &Hand) -> Vec<(NodeKind, V2)> {
    let reach = Fx::from_num(LAND * LAND);
    let mut out: Vec<(u64, NodeKind, V2)> = world
        .query::<(&GameId, &Node)>()
        .iter(world)
        .filter(|(_, n)| n.left > 0 && dist2(n.at, h.seat) <= reach)
        .map(|(id, n)| (id.0, n.kind, n.at))
        .collect();
    out.sort_unstable_by_key(|n| n.0);
    out.into_iter().map(|(_, k, p)| (k, p)).collect()
}

/// The woods to go out to, once those the hands can walk to are nearly felled.
fn groves(world: &mut World, desk: &Desk, h: &Hand) -> Option<Vec<(NodeKind, V2)>> {
    /// Steps to a tree that still make a short trip, and to one a store can be
    /// raised beside.
    const HANDY: u16 = 24;
    const OUT: i32 = 60;
    /// Wood that keeps a town going for a few minutes, and what is worth a store.
    const ENOUGH: i32 = 600;
    const WORTH: i32 = 600;
    let stores = || h.buildings.iter().filter(|p| p.b.def().store);
    if h.has(Good::Wood) > 400 || h.heads < 20 || stores().any(|p| p.rising && !p.b.standing()) {
        return None;
    }
    let works = world.resource::<Works>();
    let open = |t: Tile| {
        let lets_by = |c: &crate::works::Cell| match structure_def(c.kind).footing {
            Footing::Open | Footing::Trench => true,
            Footing::Gate(_) => c.owner == h.player,
            _ => false,
        };
        desk.map.passable(Domain::Land, t) && works.cell(t).is_none_or(lets_by)
    };
    let doors = stores().flat_map(|p| border(p.b.kind, p.b.at, p.b.facing));
    let steps = castle::Steps::from(doors, Tile::under(h.seat), OUT, open);
    let far = |at: V2| STAIR_FOOT.iter().map(|d| steps.to(Tile::under(at).step(d.0, d.1))).min().unwrap_or(u16::MAX);
    let mut handy = 0;
    let mut out: Vec<(u64, V2, i32)> = Vec::new();
    for (id, n) in world.query::<(&GameId, &Node)>().iter(world) {
        if n.kind != NodeKind::Timber || n.left <= 0 || dist2(n.at, h.seat) > LAND * LAND {
            continue;
        }
        match far(n.at) {
            0..=HANDY => handy += n.left,
            u16::MAX => {}
            _ => out.push((id.0, n.at, n.left)),
        }
    }
    if handy >= ENOUGH || out.iter().map(|n| n.2).sum::<i32>() < WORTH {
        return None;
    }
    out.sort_unstable_by_key(|n| n.0);
    Some(out.into_iter().map(|n| (NodeKind::Timber, n.1)).collect())
}

/// Its houses, yards and stores as the planners take them; walls are drawn
/// elsewhere.
pub fn lots(h: &Hand) -> Vec<Lot> {
    h.buildings.iter().filter(|p| p.b.def().pen == Pen::Single).map(|p| Lot { kind: p.b.kind, at: p.b.at, facing: p.b.facing }).collect()
}

fn lot(world: &World, desk: &Desk, h: &Hand, mind: &Mind, kind: BuildingKind, deposits: &[(NodeKind, V2)], outlying: bool) -> Option<Tile> {
    let ground = desk.study.ground();
    let plot = Ours::new(world.resource::<Works>(), &ground, h);
    let mine = lots(h);
    let t = &mind.wits.town;
    let keep = Tile::under(h.seat);
    let works = castle::works(keep, &t.line, |t| super::architect::plot(desk.map, &ground, None, t));
    let mut wall = works.bricks;
    let foot = |pieces: &[castle::Piece]| -> Vec<Tile> {
        pieces.iter().flat_map(|p| saladin_sim::placement::covered(p.kind, p.at, p.facing)).collect()
    };
    let gates = foot(&works.gates);
    wall.extend(&gates);
    wall.extend(foot(&works.towers));
    wall.sort_unstable();
    let town = Town {
        map: desk.map,
        ground: &ground,
        site: &plot,
        keep,
        front: t.front,
        door: h.keep.map_or(t.front, |k| k.1.facing),
        ring: &t.line.ring,
        wall: &wall,
        gates: &gates,
        mine: &mine,
        deposits,
        outlying,
    };
    let choices = town.lots(kind, if h.skill.arts > 0 { CHOICES } else { 1 });
    if choices.len() < 2 {
        return choices.first().map(|c| c.1);
    }
    let value = |t: Tile| town::favour(&commands::prospect(world, h.player, kind, t, 0));
    choices.iter().map(|&(worse, t)| (Fx::from_num(value(t)) - worse, std::cmp::Reverse(t))).max().map(|c| c.1.0)
}

/// Better instead of more: mail from the smithy, a hall of arms for one more
/// company, the next stage of the great work, and room for more people within the same wall.
fn improve(desk: &mut Desk, h: &Hand, free: &mut Goods, short: &mut [i32; saladin_sim::goods::GOODS]) {
    let under_way = h.buildings.iter().filter(|p| p.rising && p.b.standing()).count() as i32;
    if h.skill.arts == 0 || under_way > h.heads / 50 {
        return;
    }
    let led: Fx = h.bands.iter().map(Own::points).sum();
    let open = |kind: BuildingKind| h.standing(kind).find(|p| !p.rising && p.b.level < p.b.def().levels);
    let grand = h.skill.arts > 1 && led >= 4;
    let next = [
        (BuildingKind::Smithy, grand),
        (BuildingKind::Barracks, grand && h.heads > 50),
        (BuildingKind::GreatWork, grand),
        (BuildingKind::House, h.has(Good::Stone) > 150 && h.heads > 30),
        (BuildingKind::Store, h.has(Good::Stone) > 250 && h.heads > 50),
    ];
    for (kind, now) in next {
        let Some(p) = open(kind).filter(|_| now) else { continue };
        let price = saladin_sim::labour::work_to_raise(kind, p.b.level + 1).0;
        if free.covers(&price) {
            desk.orders.push(PlayerCommand::Upgrade { building: p.id });
            *free = less(free, &price);
            return;
        }
        if kind == BuildingKind::GreatWork || kind == BuildingKind::Smithy {
            for &g in Good::ALL {
                short[g as usize] += (price.get(g) - free.get(g)).max(0);
            }
        }
    }
}

/// A feast when there is more than enough in store and mood to be won by it.
fn feast(world: &World, desk: &mut Desk, h: &Hand) {
    let price = saladin_sim::mood::feast_price(h.heads);
    let calm = get::<Feast>(world, h.player).is_none_or(|f| f.0 <= h.tick);
    let plenty = h.has(Good::Food) > price.get(Good::Food) + 8 * h.heads && h.has(Good::Gold) > price.get(Good::Gold) + 250;
    if h.skill.arts > 1 && calm && plenty && h.mood < 88 {
        desk.orders.push(PlayerCommand::Feast);
    }
}

fn policy(desk: &mut Desk, h: &Hand, bread: i32, beds: i32) {
    let loaves = h.has(Good::Food);
    let ration = match h.policy.ration {
        _ if bread < h.heads / 2 => Ration::Half,
        Ration::Half if bread < h.heads * 2 => Ration::Half,
        // Loaves, not flour: soldiers are hired with the same bread.
        Ration::Double if loaves > 150 + h.heads * 2 => Ration::Double,
        _ if loaves > 350 + h.heads * 4 && h.mood < 70 => Ration::Double,
        _ => Ration::Full,
    };
    // Newcomers matter more than coin while there is room for them.
    let room = beds > h.heads;
    let tax = match h.mood {
        m if m < if room { CONTENT } else { 42 } => Tax::None,
        m if m < 62 => Tax::Light,
        m if m < 78 || room => Tax::Fair,
        _ => Tax::Heavy,
    };
    // A mood in between belongs to whichever tax is levied already.
    let near = tax as i32 - h.policy.tax as i32;
    let settled = near == 0 || near == 1 && matches!(h.mood, 50..=53 | 62..=64 | 78..=80);
    if ration != h.policy.ration || !settled {
        desk.orders.push(PlayerCommand::SetPolicy { ration, tax });
    }
}

/// The bell saves the people from a raid. Under a siege it would starve them:
/// nobody works or comes to live there while it rings.
fn alarm(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    let near = points(&foes_near(h, mind, h.seat, fx!("20"), FRESH));
    let on = if h.policy.alarm {
        near > 0 && h.tick < mind.wits.rung + SHUT_IN
    } else {
        near >= fx!("0.7") && (mind.wits.rung == 0 || h.tick > mind.wits.rung + 4 * SHUT_IN)
    };
    if on && !h.policy.alarm {
        mind.wits.rung = h.tick;
    }
    if on != h.policy.alarm {
        desk.orders.push(PlayerCommand::Alarm { on });
    }
}

/// People a town needs at work before it can spare any for a second company.
/// Whoever drafts them earlier stays the smaller town for the whole war.
const FIRST_HANDS: i32 = 13;

/// Half his Cause is gone and somebody hostile has much more of it left.
fn losing(world: &World, h: &Hand, mind: &Mind) -> bool {
    let theirs = |r: u64| get::<Cause>(world, r).map_or(0, |c| c.left);
    h.cause.left < 5_000 && mind.wits.rivals.iter().any(|r| h.hostile(r.player) && theirs(r.player) > h.cause.left + 1_500)
}

/// What to raise next: whatever adds most, for its price, to the host as it
/// stands against the enemy as he is known.
fn muster(world: &mut World, desk: &mut Desk, h: &Hand, mind: &mut Mind, free: &Goods) {
    let (led, cap) = commands::strength_led(world, h.player);
    let danger = points(&foes_near(h, mind, h.seat, HOME, FRESH * 2));
    let ours: Fx = points(&force(h, mind).bands);
    let home: Fx = h.bands.iter().filter(|b| !b.broken && dist2(b.at, h.seat) < 3600).map(|b| b.points()).sum();
    if danger > home * fx!("1.3") && h.heads >= 16 && h.tick > mind.wits.levied + 90 * SECOND {
        // Half a village is a high price: it is paid when it turns the day only.
        let count = (h.heads / 3).clamp(6, 16);
        let foes = foes_near(h, mind, h.seat, HOME, FRESH * 2);
        let mut line: Vec<Band> = h.bands.iter().filter(|b| !b.broken && dist2(b.at, h.seat) < 3600).map(Own::band).collect();
        line.push(Band::whole(CompanyKind::Levy, count));
        if pct(&line, &foes) >= 45 {
            mind.wits.levied = h.tick;
            desk.orders.push(PlayerCommand::Levy { count: count as u8 });
            return;
        }
    }
    // Every hour a farmer stands under arms is a field nobody works.
    let calm = danger == Fx::ZERO && h.tick > mind.wits.levied + 40 * SECOND;
    if calm && mind.wits.levied > 0 && let Some(b) = h.bands.iter().find(|b| b.kind == CompanyKind::Levy && !b.broken) {
        desk.orders.push(PlayerCommand::Dismiss { company: b.id });
        return;
    }
    // A full chest is worth nothing after the war: a lord who can pay a larger
    // host for ten minutes leads one, and stakes everything when he is losing.
    let (spare, minutes) = if losing(world, h, mind) { (free.get(Good::Gold) - 100, 3) } else { (free.get(Good::Gold) - 300, 4) };
    let hired = (1..=7).map(Fx::from_num).rfind(|&over| h.skill.arts > 0 && cap + over <= hire_cap(cap) && hire_pay(over) * minutes <= spare);
    let cap = cap + hired.unwrap_or(Fx::ZERO);
    if led + fx!("0.6") > cap {
        return;
    }
    // Every company takes hands from the fields and bread from the store: a town
    // carries only so many before it is a village with an army. Full stores feed
    // and pay some that the fields could not.
    let stored = Fx::from_num((h.has(Good::Food) / 350).min(h.has(Good::Gold) / 250));
    let carries = (Fx::from_num(h.heads - FIRST_HANDS) / i64::from(h.skill.hands_each) + stored).max(fx!("0.6"));
    if led >= carries && danger <= home {
        return;
    }
    let foes = expected(h, mind);
    let mine: Vec<Band> = h.bands.iter().filter(|b| b.men > 3).map(|b| b.band()).collect();
    let men = |r: Role| -> Fx {
        h.bands.iter().filter(|b| company_def(b.kind).role == r).map(|b| Fx::from_num(b.men) / Fx::from_num(company_def(b.kind).men)).sum()
    };
    let (foot, shot, horse, engines) = (men(Role::Foot), men(Role::Missile), men(Role::Horse), men(Role::Engine));
    let queued = |id: u64| get::<Yard>(world, id).map_or(9, |y| y.queue.len());
    // With room for few more banners, or more in store than he can spend, a wise
    // lord asks who is best and no longer who is cheapest.
    let rich = h.has(Good::Food) > 500 && h.has(Good::Gold) > 300;
    let few = h.skill.arts > 1 && cap - led < 4 && danger == Fx::ZERO;
    let dear = match h.skill.arts {
        _ if few => Fx::ZERO,
        1.. if cap - led < 3 || rich => fx!("0.2"),
        _ => Fx::ONE,
    };
    let walls = walls_known(world, h);
    let mut best: Option<(Fx, u64, CompanyKind)> = None;
    let mut wish: Option<(Fx, CompanyKind)> = None;
    for p in h.buildings.iter().filter(|p| p.b.standing()) {
        for &kind in p.b.def().raises {
            let def = company_def(kind);
            if def.side.is_some_and(|s| s != h.side) || def.role == Role::Hull || queued(p.id) > 0 || led + def.weight > cap {
                continue;
            }
            let whole = Band::whole(kind, i32::from(def.men));
            let mut with = mine.clone();
            with.push(whole);
            let gain = power(&with, &foes) - power(&mine, &foes);
            let price = Fx::from_num(cost(&def.price)) / 100;
            let mut worth = gain / (price * dear + def.weight * fx!("1.2"));
            worth *= match def.role {
                Role::Foot if foot < fx!("1.5") => fx!("1.6"),
                Role::Missile if shot * 2 > foot + horse => fx!("0.4"),
                Role::Missile if shot < 1 && foot >= 1 => fx!("1.4"),
                Role::Horse if horse == 0 => fx!("1.7"),
                Role::Horse if horse > foot + Fx::ONE => fx!("0.6"),
                _ => Fx::ONE,
            };
            worth *= match (h.persona, def.role) {
                (Persona::Raider, Role::Horse) => fx!("1.4"),
                (Persona::Zealot, Role::Foot | Role::Horse) => fx!("1.15"),
                (Persona::Steward, Role::Missile) => fx!("1.2"),
                _ => Fx::ONE,
            };
            if def.role == Role::Engine {
                let most = if h.persona == Persona::Besieger { 3 } else { 2 };
                if !walls || engines >= most || foot + horse + shot < 3 {
                    continue;
                }
                worth = if engines == 0 { Fx::from_num(1000) } else { Fx::from_num(20) };
            }
            if wish.is_none_or(|w| (worth, std::cmp::Reverse(kind)) > (w.0, std::cmp::Reverse(w.1))) {
                wish = Some((worth, kind));
            }
            let fed = free.get(Good::Food) - def.price.get(Good::Food) >= if danger > home { 10 } else { 40 + h.heads * 2 };
            if free.covers(&def.price) && fed && best.is_none_or(|b| (worth, std::cmp::Reverse(p.id)) > (b.0, std::cmp::Reverse(b.1))) {
                best = Some((worth, p.id, kind));
            }
        }
    }
    let Some((worth, at, kind)) = best else { return };
    // Better to wait a little for the right men than to fill up with others,
    // unless they are needed now.
    // What no workshop of his makes will not come by waiting.
    let smith = h.standing(BuildingKind::Smithy).next().is_some();
    let comes = |k: CompanyKind| smith && free.get(Good::Iron) > 0 || free.get(Good::Arms) >= company_def(k).price.get(Good::Arms);
    let saving = wish.is_some_and(|(w, k)| k != kind && w > worth * if few { fx!("1.15") } else { fx!("2") } && comes(k)) && danger == Fx::ZERO && ours >= 1;
    if !saving {
        desk.orders.push(PlayerCommand::Raise { at, kind, count: 1 });
    }
}

fn cost(price: &Goods) -> i32 {
    Good::ALL
        .iter()
        .map(|&g| {
            price.get(g)
                * match g {
                    Good::Gold => 2,
                    Good::Arms => 5,
                    Good::Iron | Good::Pitch => 3,
                    _ => 1,
                }
        })
        .sum::<i32>()
        / 2
}

fn expected(h: &Hand, mind: &Mind) -> Vec<Band> {
    let seen: Vec<Band> = mind
        .sightings
        .iter()
        .filter(|s| s.owner != 0 && matches!(s.what, Seen::Company { .. }))
        .filter_map(|s| weigh(h, s))
        .collect();
    if seen.len() >= 2 {
        return seen;
    }
    [CompanyKind::Levy, CompanyKind::SpearGuard, CompanyKind::Archers, CompanyKind::Turcopoles]
        .map(|k| Band::whole(k, 10))
        .to_vec()
}

fn walls_known(world: &World, h: &Hand) -> bool {
    let sight = world.resource::<Vision>().0.get(usize::from(h.team));
    let stone = |m: &&Memory| {
        h.hostile(m.owner) && m.owner != 0 && matches!(m.kind, BuildingKind::Wall | BuildingKind::Palisade | BuildingKind::Gatehouse)
    };
    sight.is_some_and(|s| s.memory.iter().filter(stone).count() > 8)
}

fn honours(desk: &mut Desk, h: &Hand) {
    if let Some(b) = h.bands.iter().find(|b| b.honours > 0 && b.trait_.is_none()) {
        let trait_ = match company_def(b.kind).role {
            Role::Horse => saladin_sim::Trait::HardRiders,
            Role::Foot => saladin_sim::Trait::Steady,
            _ => saladin_sim::Trait::Frugal,
        };
        desk.orders.push(PlayerCommand::Honour { company: b.id, trait_ });
    }
    let carried = h.bands.iter().any(|b| b.standard != saladin_sim::Standard::None);
    if !carried && h.standing(BuildingKind::Shrine).next().is_some() && h.has(Good::Gold) > 200 {
        let who = h.bands.iter().filter(|b| company_def(b.kind).role == Role::Foot && b.men > 6).max_by_key(|b| (b.men, b.id));
        if let Some(b) = who {
            desk.orders.push(PlayerCommand::Attach { company: b.id, standard: saladin_sim::Standard::Preacher });
        }
    }
}

/// Sells what the stores overflow with for what is wanted most, or for coin.
fn trade(desk: &mut Desk, h: &Hand, mind: &mut Mind, short: &[i32; saladin_sim::goods::GOODS]) {
    if h.standing(BuildingKind::Market).next().is_none() || h.tick < mind.wits.traded + 12 * SECOND {
        return;
    }
    let keep = |g: Good| match g {
        Good::Food | Good::Gold => 260,
        Good::Grain => 120,
        Good::Flour => 200,
        _ => 180,
    };
    let (smith, iron) = (h.standing(BuildingKind::Smithy).next().is_some(), h.has(Good::Iron));
    let spare = |g: Good| h.has(g) - short[g as usize].max(0) - keep(g);
    let lack = |g: Good| match g {
        // Whoever has no iron buys what the smith would have made.
        Good::Arms => (if smith && iron > 0 { 12 } else { 48 }) - h.has(g),
        Good::Iron => if smith { 60 - iron - h.has(Good::Arms) } else { 0 },
        Good::Food => h.heads * 2 - h.has(g),
        Good::Gold => 200 - h.has(g),
        _ => (short[g as usize] + 40 - h.has(g)).min(200),
    };
    let sell = [Good::Wood, Good::Stone, Good::Food, Good::Grain, Good::Flour, Good::Iron, Good::Pitch, Good::Gold]
        .into_iter()
        .filter(|&g| spare(g) >= 50)
        .max_by_key(|&g| (spare(g), std::cmp::Reverse(g)));
    let Some(sell) = sell else { return };
    let buy = [Good::Food, Good::Stone, Good::Wood, Good::Iron, Good::Arms, Good::Gold]
        .into_iter()
        .filter(|&g| g != sell && lack(g) >= 10)
        .max_by_key(|&g| (lack(g), std::cmp::Reverse(g)));
    let rich = spare(sell) > 250 && sell != Good::Gold && h.has(Good::Gold) < 2_500;
    if let Some(buy) = buy.or(rich.then_some(Good::Gold)) {
        mind.wits.traded = h.tick;
        // A store that overflows is emptied by the shipload.
        let amount = if spare(sell) > 500 { 150 } else { 50 };
        desk.orders.push(PlayerCommand::Trade { sell, amount, buy });
    }
}

fn grants(world: &mut World, desk: &mut Desk, h: &Hand, mind: &Mind) {
    let mut mine: Vec<(u64, SiteKind, Grant)> = world
        .query::<(&GameId, &Owner, &Site)>()
        .iter(world)
        .filter(|(_, o, _)| o.0 == h.player)
        .map(|(id, _, s)| (id.0, s.kind, s.grant))
        .collect();
    mine.sort_unstable_by_key(|s| s.0);
    let city = mind.wits.holdings.iter().find(|s| s.kind == SiteKind::City).map_or(0, |s| s.owner);
    // While another holds the City, priests at home turn much of the loss away.
    let bleeding = h.skill.arts > 1 && city != 0 && h.hostile(city) && h.cause.left < 8_000;
    let villages = mine.iter().filter(|s| s.1 == SiteKind::Village).map(|s| s.0);
    // More banners first for those who live by them, then income.
    // Stores nobody can spend are worth less than men who can be led.
    let rich = h.has(Good::Food) > 500 && h.has(Good::Gold) > 300 && h.has(Good::Wood) > 400;
    for (n, site) in villages.enumerate() {
        let want = match h.persona {
            _ if bleeding && n < 2 => Grant::Endowment,
            _ if rich && h.cause.left >= 4_000 => Grant::Fief,
            Persona::Raider | Persona::Zealot if n < 2 => Grant::Fief,
            Persona::Besieger if n == 0 => Grant::Fief,
            _ if h.cause.left < 5_000 && n > 0 => Grant::Endowment,
            _ => Grant::Demesne,
        };
        if mine.iter().any(|s| s.0 == site && s.2 != want) {
            desk.orders.push(PlayerCommand::SetGrant { site, grant: want });
            return;
        }
    }
}

/// With the Keep gone there is no town to run, only soldiers to feed: a camp
/// near the others keeps the realm alive.
fn shift(world: &World, desk: &mut Desk, h: &Hand) {
    let price = structure_def(BuildingKind::Camp).price;
    let any = h.buildings.iter().any(|p| p.b.def().store);
    if any || h.heads == 0 || !h.stock.covers(&price) {
        return;
    }
    let ground = desk.study.ground();
    let plot = Ours::new(world.resource::<Works>(), &ground, h);
    if let Some(at) = pitch(desk.map, &plot, Tile::under(h.seat)) {
        desk.orders.push(PlayerCommand::Build { kind: BuildingKind::Camp, at, facing: 0 });
    }
}

/// Camps on the road to the City and to its villages. A place counts for its
/// lord only while a chain of his places joins it to his seat, and a host draws
/// bread and water from the same camps. True when one is wanted now.
fn camps(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind, free: &Goods) -> bool {
    let kind = BuildingKind::Camp;
    let sore = mind.wits.town.refused.iter().any(|&(k, t)| k == kind as u8 && h.tick < t + SULK);
    let rising = h.buildings.iter().any(|p| p.b.kind == kind && !p.b.standing());
    if sore || rising || h.heads < 18 || h.secs() < 270 {
        return false;
    }
    let near = |a: V2, b: V2| dist2(a, b) <= CHAIN * CHAIN;
    let mine = mind.wits.holdings.iter().filter(|s| s.owner == h.player).map(|s| s.at.centre());
    let mut loose: Vec<V2> = h.buildings.iter().filter(|p| p.b.standing() && p.b.def().store).map(|p| p.b.centre()).chain(mine).collect();
    let mut chain = vec![h.seat];
    let mut i = 0;
    while let Some(&from) = chain.get(i) {
        i += 1;
        loose.retain(|&p| {
            let joins = near(from, p);
            if joins {
                chain.push(p);
            }
            !joins
        });
    }
    let bound = mind.plan.as_ref().filter(|p| p.goal == Goal::Claim).map(|p| p.subject);
    let within = |s: &saladin_sim::mind::Holding| match s.kind {
        SiteKind::City => !h.hostile(s.owner) || bound == Some(s.site),
        SiteKind::Well => false,
        _ => s.owner == h.player,
    };
    let mut goals: Vec<(bool, Fx, V2)> = mind
        .wits
        .holdings
        .iter()
        .filter(|s| within(s))
        .map(|s| (s.kind != SiteKind::City, dist2(s.at.centre(), h.seat), s.at.centre()))
        .filter(|g| !chain.iter().any(|&p| near(p, g.2)))
        .collect();
    goals.sort_unstable_by_key(|g| (g.0, g.1));
    let ground = desk.study.ground();
    for (_, _, goal) in goals {
        // The furthest point of the road that the chain still reaches.
        let field = desk.study.field(goal, false);
        let road = ground.way(&field, h.seat);
        let Some(spot) = road.iter().map(|&c| ground.at(usize::from(c))).find(|&at| chain.iter().any(|&p| near(p, at))) else {
            continue;
        };
        if chain.iter().any(|&p| dist2(p, spot) < 400) || !foes_near(h, mind, spot, fx!("30"), FRESH * 6).is_empty() {
            continue;
        }
        if !free.covers(&structure_def(kind).price) {
            return true;
        }
        let plot = Ours::new(world.resource::<Works>(), &ground, h);
        match pitch(desk.map, &plot, Tile::under(spot)) {
            Some(at) => desk.orders.push(PlayerCommand::Build { kind, at, facing: 0 }),
            None => mind.wits.town.refused.push((kind as u8, h.tick)),
        }
        return true;
    }
    false
}

/// The free lot for a camp nearest to a place.
fn pitch(map: &Map, plot: &Ours, home: Tile) -> Option<Tile> {
    (0..=14i32)
        .flat_map(|r| (-r..=r).flat_map(move |y| (-r..=r).map(move |x| (r, x, y))))
        .filter(|&(r, x, y)| x.abs().max(y.abs()) == r)
        .map(|(_, x, y)| home.step(x, y))
        .find(|&t| saladin_sim::placement::check(map, plot, BuildingKind::Camp, t, 0).is_ok())
}

/// Whether the present plan is one the town should spend for.
pub fn at_war(mind: &Mind) -> bool {
    mind.plan.as_ref().is_some_and(|p| matches!(p.goal, Goal::Meet | Goal::Besiege | Goal::Relieve))
}

/// Whether a river or a lake runs where the town will stand.
fn water_near(world: &World, keep: saladin_sim::Tile) -> bool {
    let map = world.resource::<Map>();
    (-24..=24).step_by(2).any(|y| (-24..=24).step_by(2).any(|x| map.is_fresh_water(keep.step(x, y))))
}
