use super::*;
use saladin_sim::fortress::burn_secs;
use saladin_sim::placement::{self, Site as Ground};
use saladin_sim::labour::room_in;
use saladin_sim::mood;
use saladin_sim::prospect::{self, Effect, Neighbour};
use saladin_sim::structures::{GREAT_CAUSE, Pen, price_at, structure_def};
use saladin_sim::{BuildState, Fx, Goods};

const TRADE_MAX: i32 = 1000;

pub(super) fn carry_out(world: &mut World, player: u64, command: PlayerCommand) -> Result<(), Why> {
    use PlayerCommand as C;
    match command {
        C::Build { kind, at, facing } => {
            check_build(world, player, kind, at, facing % 4).map_err(Why::Place)?;
            let facing = saladin_sim::placement::fronting(world.resource::<Map>(), kind, at, facing);
            rub_out(world, player, kind, at, facing);
            blueprint(world, player, kind, at, facing, 1, None);
            Ok(())
        }
        C::Draw { kind, corners, thick, level, towers } => draw(world, player, kind, &corners, thick, level, towers),
        C::Cancel { building, whole } => cancel(world, player, building, whole),
        C::Upgrade { building } => {
            let e = own(world, player, building)?;
            let b = *world.get::<Building>(e).ok_or(Why::WrongKind)?;
            if !b.standing() || b.level >= b.def().levels || world.get::<Raising>(e).is_some() {
                return Err(Why::Nothing);
            }
            let together = match b.def().pen {
                Pen::Line => world.resource::<Works>().stretch(b.at),
                Pen::Single => vec![building],
            };
            for id in together {
                let e = own(world, player, id)?;
                if world.get::<Raising>(e).is_none() {
                    world.entity_mut(e).insert(fresh_work(building));
                }
            }
            Ok(())
        }
        C::Demolish { buildings } => demolish(world, player, buildings),
        C::SetGate { building, stance } => {
            let e = own(world, player, building)?;
            let mut gate = world.get_mut::<Gate>(e).ok_or(Why::WrongKind)?;
            gate.stance = stance;
            Ok(())
        }
        C::Ignite { building } => {
            let e = own(world, player, building)?;
            let b = *world.get::<Building>(e).ok_or(Why::WrongKind)?;
            if b.kind != BuildingKind::PitchTrench || !b.standing() {
                return Err(Why::WrongKind);
            }
            let until = world.resource::<Tick>().0 + 20 * TICKS_PER_SECOND;
            world.entity_mut(e).insert_if_new(Burning { until });
            Ok(())
        }
        C::Prioritise { building, first } => {
            let e = own(world, player, building)?;
            world.get_mut::<Raising>(e).ok_or(Why::Nothing)?.turn = if first { 0 } else { 1 };
            Ok(())
        }
        C::SetLabour { shares } => {
            if shares.iter().all(|&s| s == 0) || shares.iter().any(|&s| s > 100) {
                return Err(Why::Nothing);
            }
            get_mut::<Policy>(world, player).ok_or(Why::Gone)?.labour = shares;
            Ok(())
        }
        C::SetPolicy { ration, tax } => {
            let mut p = get_mut::<Policy>(world, player).ok_or(Why::Gone)?;
            (p.ration, p.tax) = (ration, tax);
            Ok(())
        }
        C::Assign { settlers, work } => {
            if get::<Node>(world, work).is_none() {
                own(world, player, work)?;
            }
            settle(world, player, settlers, |s| {
                (s.work, s.pinned, s.wait) = (work, true, None);
                ashore(s, Errand::ToWork);
            })
        }
        C::Release { settlers } => settle(world, player, settlers, |s| {
            (s.work, s.pinned, s.wait) = (0, false, None);
            ashore(s, Errand::Idle);
        }),
        C::Alarm { on } => {
            get_mut::<Policy>(world, player).ok_or(Why::Gone)?.alarm = on;
            Ok(())
        }
        C::Rally { building, at } => {
            let e = own(world, player, building)?;
            world.get_mut::<Yard>(e).ok_or(Why::WrongKind)?.rally = at;
            Ok(())
        }
        C::Trade { sell, amount, buy } => trade(world, player, sell, amount, buy),
        C::Halt { building, paused } => {
            let e = own(world, player, building)?;
            world.get_mut::<Workshop>(e).ok_or(Why::WrongKind)?.paused = paused;
            Ok(())
        }
        C::Feast => feast(world, player),
        _ => Err(Why::WrongKind),
    }
}

/// The ground as one player sees it when he wants to build.
struct Plot<'w> {
    works: &'w Works,
    player: u64,
    deposits: Vec<(Tile, saladin_sim::NodeKind)>,
    kinds: Vec<BuildingKind>,
    anchors: Vec<V2>,
}

impl<'w> Plot<'w> {
    fn read(world: &'w World, player: u64) -> Plot<'w> {
        let mut deposits = Vec::new();
        if let Some(mut q) = world.try_query::<&Node>() {
            deposits.extend(q.iter(world).map(|n| (Tile::under(n.at), n.kind)));
        }
        deposits.sort_unstable_by_key(|d| d.0);
        let (mut kinds, mut anchors) = (Vec::new(), Vec::new());
        if let Some(mut q) = world.try_query::<(&Owner, &Building)>() {
            for (_, b) in q.iter(world).filter(|(o, b)| o.0 == player && b.standing()) {
                kinds.push(b.kind);
                // Walls do not carry a town outward, or a line of them would.
                if b.def().pen == Pen::Single {
                    anchors.push(b.centre());
                }
            }
        }
        Plot { works: world.resource::<Works>(), player, deposits, kinds, anchors }
    }
}

impl Ground for Plot<'_> {
    fn piece(&self, t: Tile) -> Option<(BuildingKind, bool)> {
        if let Some(kind) = self.works.planned(self.player, t) {
            return Some((kind, true));
        }
        let c = self.works.cell(t)?;
        (c.state != BuildState::Rubble).then_some((c.kind, c.owner == self.player))
    }
    fn deposit(&self, t: Tile) -> Option<saladin_sim::NodeKind> {
        self.deposits.binary_search_by_key(&t, |d| d.0).ok().map(|i| self.deposits[i].1)
    }
    fn has(&self, kind: BuildingKind) -> bool {
        self.kinds.contains(&kind)
    }
    fn anchors(&self) -> &[V2] {
        &self.anchors
    }
}

/// Whether `player` may put this here. The ghost, the command and the bot ask
/// this and nothing else.
pub fn check_build(world: &World, player: u64, kind: BuildingKind, at: Tile, facing: u8) -> Result<(), Fault> {
    if kind == BuildingKind::GreatWork
        && let Some(mut q) = world.try_query::<(&Owner, &Building)>()
        && q.iter(world).any(|(o, b)| o.0 == player && b.kind == kind && b.state != BuildState::Rubble)
    {
        return Err(Fault::OnlyOne);
    }
    placement::check(world.resource::<Map>(), &Plot::read(world, player), kind, at, facing)
}

/// The tiles a line through `corners` would take.
pub fn laid(world: &World, player: u64, kind: BuildingKind, corners: &[Tile], thick: u8) -> Vec<Tile> {
    placement::laid(world.resource::<Map>(), &Plot::read(world, player), kind, corners, thick)
}

/// The same question for every tile of a line, with one look at the town. A
/// line's own tiles cannot collide.
pub fn check_line(world: &World, player: u64, kind: BuildingKind, tiles: &[Tile]) -> Vec<Result<(), Fault>> {
    let plot = Plot::read(world, player);
    let map = world.resource::<Map>();
    tiles.iter().map(|&t| placement::check(map, &plot, kind, t, 0)).collect()
}

fn fresh_work(batch: u64) -> Raising {
    Raising { done: Fx::ZERO, paid: Goods::NONE, batch, turn: 1 }
}

fn blueprint(
    world: &mut World,
    player: u64,
    kind: BuildingKind,
    at: Tile,
    facing: u8,
    level: u8,
    batch: Option<u64>,
) -> u64 {
    let b = Building { kind, at, facing, level, state: BuildState::Blueprint };
    let batch = batch.unwrap_or(world.resource::<NextEntityId>().0);
    let id = spawn(world, (Owner(player), b, fresh_work(batch), Health { hp: 1, max: 1 }));
    let team = team_of(world, player);
    world.resource_mut::<Works>().put(id, player, team, &b, false);
    id
}

/// Drawings of his own that a new one takes the place of are called off.
fn rub_out(world: &mut World, player: u64, kind: BuildingKind, at: Tile, facing: u8) {
    let works = world.resource::<Works>();
    let mut ids: Vec<u64> = placement::covered(kind, at, facing).filter_map(|t| works.plan(player, t)).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return;
    }
    for id in ids {
        let paid = get::<Raising>(world, id).map_or(Goods::NONE, |r| r.paid);
        refund(world, player, &paid);
        despawn(world, id);
    }
    Works::rebuild(world);
}

/// The Keep a player calls home: the one he began with while he holds it, else
/// whichever of those he has taken lies nearest to it.
pub fn home_keep(world: &World, player: u64) -> Option<(u64, Building)> {
    let colour = get::<Realm>(world, player)?.colour;
    let first = world.resource::<Map>().seats().get(usize::from(colour)).map(|s| s.keep.centre());
    world
        .try_query::<(&GameId, &Owner, &Building)>()?
        .iter(world)
        .filter(|(_, o, b)| o.0 == player && b.kind == BuildingKind::Keep && b.standing())
        .min_by_key(|(id, _, b)| (first.map_or(Fx::ZERO, |f| saladin_sim::dist2(f, b.centre())), id.0))
        .map(|(id, _, b)| (id.0, *b))
}

fn home(world: &World, player: u64) -> V2 {
    home_keep(world, player).map_or(V2::ZERO, |k| k.1.centre())
}

/// Where a piece held at `at` belongs, as the hand that holds it means it.
pub fn fit(world: &World, player: u64, kind: BuildingKind, at: V2, facing: u8) -> Option<(Tile, u8)> {
    placement::fit(world.resource::<Map>(), &Plot::read(world, player), kind, at, facing, home(world, player))
}

/// Towers a drawn curtain would get.
pub fn towers_along(world: &World, player: u64, corners: &[Tile]) -> Vec<Tile> {
    placement::towers_along(world.resource::<Map>(), &Plot::read(world, player), corners)
}

/// Tiles from the Keep a wall is looked for round it.
const RING: i32 = 48;

/// Whether his curtain, drawn pieces included, would close round his Keep with
/// these tiles added, and how many gates it has. `None` while it is open: one can
/// walk far off, or to the Keep of another.
pub fn ring(world: &World, player: u64, added: &[Tile]) -> Option<usize> {
    let (map, works) = (world.resource::<Map>(), world.resource::<Works>());
    let from = Tile::under(home(world, player));
    let side = 2 * RING + 1;
    let slot = |t: Tile| ((t.ty - from.ty + RING) * side + t.tx - from.tx + RING) as usize;
    let mut seen = vec![false; (side * side) as usize];
    added.iter().filter(|t| (t.tx - from.tx).abs() <= RING && (t.ty - from.ty).abs() <= RING).for_each(|&t| seen[slot(t)] = true);
    let strange = |t: Tile| works.cell(t).is_some_and(|c| c.kind == BuildingKind::Keep && c.owner != player);
    let mut gates: Vec<u64> = Vec::new();
    let mut open = vec![from];
    seen[slot(from)] = true;
    while let Some(t) = open.pop() {
        for (dx, dy) in saladin_sim::fortress::STAIR_FOOT {
            let n = t.step(dx, dy);
            if (n.tx - from.tx).abs() > RING || (n.ty - from.ty).abs() > RING || strange(n) {
                return None;
            }
            if std::mem::replace(&mut seen[slot(n)], true) || !map.contains(n) {
                continue;
            }
            let stands = works.cell(n).filter(|c| c.owner == player && c.state != BuildState::Rubble).map(|c| (c.id, c.kind));
            let piece = stands.or_else(|| Some((works.plan(player, n)?, works.planned(player, n)?)));
            match piece.filter(|p| placement::is_curtain(p.1)) {
                Some((id, BuildingKind::Gatehouse)) => gates.push(id),
                Some(_) => {}
                None if map.passable(saladin_sim::Domain::Land, n) => open.push(n),
                None => {}
            }
        }
    }
    gates.sort_unstable();
    gates.dedup();
    Some(gates.len())
}

fn draw(
    world: &mut World,
    player: u64,
    kind: BuildingKind,
    corners: &[Tile],
    thick: u8,
    level: u8,
    towers: bool,
) -> Result<(), Why> {
    let def = structure_def(kind);
    if def.pen != Pen::Line || !(1..=def.levels).contains(&level) {
        return Err(Why::WrongKind);
    }
    let map = world.resource::<Map>();
    if corners.is_empty() || corners.len() > placement::LINE_CORNERS || corners.iter().any(|&t| !map.contains(t)) {
        return Err(Why::TooMany);
    }
    let towers = if towers && kind == BuildingKind::Wall { towers_along(world, player, corners) } else { Vec::new() };
    let tiles = laid(world, player, kind, corners, thick);
    let verdicts = check_line(world, player, kind, &tiles);
    let fault = verdicts.iter().find_map(|v| v.err());
    // A gap where a cliff or an older wall already stands is the wish.
    let fits: Vec<Tile> = tiles.into_iter().zip(&verdicts).filter(|(_, v)| v.is_ok()).map(|(t, _)| t).collect();
    if fits.is_empty() && towers.is_empty() {
        return Err(fault.map_or(Why::Nothing, Why::Place));
    }
    let batch = world.resource::<NextEntityId>().0;
    for &at in &towers {
        rub_out(world, player, BuildingKind::Tower, at, 0);
        blueprint(world, player, BuildingKind::Tower, at, 0, 1, Some(batch));
    }
    let covered = |t: &Tile| towers.iter().any(|&at| placement::covered(BuildingKind::Tower, at, 0).any(|c| c == *t));
    for t in fits.into_iter().filter(|t| !covered(t)) {
        rub_out(world, player, kind, t, 0);
        blueprint(world, player, kind, t, 0, level, Some(batch));
    }
    Ok(())
}

fn cancel(world: &mut World, player: u64, building: u64, whole: bool) -> Result<(), Why> {
    let e = own(world, player, building)?;
    let batch = world.get::<Raising>(e).ok_or(Why::Nothing)?.batch;
    let mut ids = vec![building];
    if whole {
        let mut all = world.query::<(&GameId, &Owner, &Raising)>();
        ids = all.iter(world).filter(|(_, o, r)| o.0 == player && r.batch == batch).map(|(id, ..)| id.0).collect();
        ids.sort_unstable();
    }
    for id in ids {
        call_off(world, player, id)?;
    }
    Works::rebuild(world);
    Ok(())
}

/// Stops the work on a piece and gives back what went into it.
fn call_off(world: &mut World, player: u64, id: u64) -> Result<(), Why> {
    let e = own(world, player, id)?;
    let paid = world.get::<Raising>(e).ok_or(Why::Nothing)?.paid;
    refund(world, player, &paid);
    // An upgrade called off leaves the building it was raising.
    if world.get::<Building>(e).is_some_and(|b| b.standing()) {
        world.entity_mut(e).remove::<Raising>();
    } else {
        despawn(world, id);
    }
    Ok(())
}

/// What taking this down gives back: all that went into a site, and up to half
/// the price of what stands.
pub fn recovers(world: &World, id: u64) -> Goods {
    let Some(b) = get::<Building>(world, id) else { return Goods::NONE };
    if !b.standing() {
        return get::<Raising>(world, id).map_or(Goods::NONE, |r| r.paid);
    }
    get::<Health>(world, id).map_or(Goods::NONE, |hp| price_at(b.kind, b.level).share(hp.hp, hp.max.max(1) * 2))
}

/// Takes down every one of these it can. Refused only when none could be.
fn demolish(world: &mut World, player: u64, mut ids: Vec<u64>) -> Result<(), Why> {
    ids.sort_unstable();
    ids.dedup();
    let mut last = Err(Why::Nothing);
    for id in ids {
        let gone = take_down(world, player, id);
        last = last.or(gone);
    }
    Works::rebuild(world);
    last
}

fn take_down(world: &mut World, player: u64, id: u64) -> Result<(), Why> {
    let b = *world.get::<Building>(own(world, player, id)?).ok_or(Why::WrongKind)?;
    if b.kind == BuildingKind::Keep {
        return Err(Why::WrongKind);
    }
    if !b.standing() {
        return call_off(world, player, id);
    }
    let back = recovers(world, id);
    refund(world, player, &back);
    pull_down(world, id);
    Ok(())
}

/// Everything this place would bring with it, good and bad, before it is
/// built. The interface shows it with the ghost and the bot weighs it.
pub fn prospect(world: &World, player: u64, kind: BuildingKind, at: Tile, facing: u8) -> Vec<Effect> {
    let mut town = Vec::new();
    if let Some(mut q) = world.try_query::<(&GameId, &Owner, &Building)>() {
        let mut all: Vec<(u64, Building)> = q
            .iter(world)
            .filter(|(_, o, b)| o.0 == player && b.state != BuildState::Rubble && (b.def().pen == Pen::Single || burn_secs(b.kind).is_some()))
            .map(|(id, _, b)| (id.0, *b))
            .collect();
        all.sort_unstable_by_key(|b| b.0);
        town.extend(all.into_iter().map(|(_, b)| Neighbour { kind: b.kind, at: b.at, facing: b.facing }));
    }
    let mut deposits = Vec::new();
    if let Some(mut q) = world.try_query::<&Node>() {
        deposits.extend(q.iter(world).filter(|n| n.left > 0).map(|n| (n.kind, Tile::under(n.at), n.cap)));
    }
    let team = team_of(world, player);
    let (map, works) = (world.resource::<Map>(), world.resource::<Works>());
    let toll = |t: Tile, service: bool| crate::systems::toll(map, works, team, t, service);
    let this = Neighbour { kind, at, facing: facing % 4 };
    prospect::effects(map, this, &town, &deposits, |t| toll(t, false), |t| toll(t, true))
}

fn feast(world: &mut World, player: u64) -> Result<(), Why> {
    let now = world.resource::<Tick>().0;
    if get::<Feast>(world, player).ok_or(Why::Gone)?.0 > now {
        return Err(Why::NotNow);
    }
    let mut all = world.query_filtered::<&Owner, With<Settler>>();
    let heads = all.iter(world).filter(|o| o.0 == player).count() as i32;
    pay(world, player, &mood::feast_price(heads))?;
    get_mut::<Feast>(world, player).ok_or(Why::Gone)?.0 = now + mood::FEAST_SECS * TICKS_PER_SECOND;
    Ok(())
}

/// A building falls to fire or the enemy: with a store goes its share of
/// everything in the stores.
pub fn raze(world: &mut World, id: u64) {
    if let (Some(&b), Some(&Owner(owner))) = (get::<Building>(world, id), get::<Owner>(world, id))
        && b.standing()
        && b.def().store
    {
        let mut all = world.query::<(&Owner, &Building)>();
        let room: i32 = all.iter(world).filter(|(o, b)| o.0 == owner && b.standing()).map(|(_, b)| room_in(b.kind, b.level)).sum();
        let lost = room_in(b.kind, b.level);
        if let Some(mut t) = get_mut::<Treasury>(world, owner).filter(|_| room > 0) {
            for good in Good::ALL.iter().copied().filter(|&g| g != Good::Gold) {
                let part = i64::from(t.0.get(good)) * i64::from(lost) / i64::from(room);
                t.0.add(good, -(part as i32));
            }
        }
    }
    let owner = get::<Owner>(world, id).map_or(0, |o| o.0);
    pull_down(world, id);
    world.resource_mut::<Chronicle>().0.push(Event::Razed { building: id, owner });
    Works::rebuild(world);
}

/// Take a building away, letting out whoever was inside.
fn pull_down(world: &mut World, id: u64) {
    if let (Some(&b), Some(&Owner(owner))) = (get::<Building>(world, id), get::<Owner>(world, id))
        && b.kind == BuildingKind::GreatWork
        && b.standing()
        && let Some(mut c) = get_mut::<Cause>(world, owner)
    {
        c.left -= GREAT_CAUSE[..usize::from(b.level)].iter().sum::<i32>();
    }
    super::turn_out(world, id);
    despawn(world, id);
}

/// Nobody steps out of a boat on the water: he turns for home and does it there.
fn ashore(s: &mut Settler, then: Errand) {
    s.errand = match s.errand {
        Errand::Afloat(trip) => Errand::Afloat(Voyage { leg: Leg::Home, ..trip }),
        _ => then,
    };
}

fn settle(world: &mut World, player: u64, ids: Vec<u64>, change: impl Fn(&mut Settler)) -> Result<(), Why> {
    let mut last = Err(Why::Nothing);
    for id in ids {
        match own(world, player, id) {
            Ok(e) => {
                if let Some(mut s) = world.get_mut::<Settler>(e) {
                    change(&mut s);
                    last = Ok(());
                }
            }
            Err(why) if last.is_err() => last = Err(why),
            Err(_) => {}
        }
    }
    last
}

/// Goods change hands through gold, at the prices of the day.
fn trade(world: &mut World, player: u64, sell: Good, amount: i32, buy: Good) -> Result<(), Why> {
    if amount <= 0 || amount > TRADE_MAX || sell == buy {
        return Err(Why::Nothing);
    }
    let mut all = world.query::<(&Owner, &Building)>();
    if !all.iter(world).any(|(o, b)| o.0 == player && b.kind == BuildingKind::Market && b.standing()) {
        return Err(Why::Place(Fault::Requires(BuildingKind::Market)));
    }
    let before = get::<Prices>(world, player).ok_or(Why::Gone)?.0;
    let (gold, prices) = if sell == Good::Gold { (amount, before) } else { before.sell(sell, amount) };
    let (gained, change, prices) = if buy == Good::Gold {
        (gold, 0, prices)
    } else {
        let gained = prices.affordable(buy, gold, TRADE_MAX);
        let (cost, prices) = prices.buy(buy, gained);
        (gained, gold - cost, prices)
    };
    if gained == 0 {
        return Err(Why::TooFew);
    }
    pay(world, player, &Goods::of(&[(sell, amount)]))?;
    refund(world, player, &Goods::of(&[(buy, gained), (Good::Gold, change)]));
    get_mut::<Prices>(world, player).ok_or(Why::Gone)?.0 = prices;
    Ok(())
}
