//! Towns and battles, roughly: enough bread, men and blood for a campaign to be
//! about something. Replace each part with the real one as it lands.

use bevy_app::App;
use bevy_ecs::prelude::*;
use saladin_protocol::Event;
use saladin_protocol::systems::{Band, Lay};
use saladin_protocol::*;
use saladin_sim::nerve::{NERVE_BREAK, NERVE_MAX, NERVE_RALLY, loss_per_man};
use saladin_sim::*;

/// How well each player's town does, in shares of an average one.
#[derive(Resource)]
pub struct Towns(pub Vec<Town>);

pub struct Town {
    pub player: u64,
    pub worth: f64,
    purse: [f64; 5],
    halls: usize,
}

impl Town {
    pub fn new(player: u64, worth: f64) -> Town {
        Town { player, worth, purse: [0.0; 5], halls: 0 }
    }
}

#[derive(Resource)]
pub struct Dice(pub Rng);

impl Dice {
    /// Between nought and one.
    pub fn roll(&mut self) -> f64 {
        self.0.next_fx().to_num()
    }
}

/// When an average town puts each of these up, in minutes.
const HALLS: [(BuildingKind, f64); 6] = [
    (BuildingKind::Store, 0.7),
    (BuildingKind::Barracks, 1.4),
    (BuildingKind::Market, 2.8),
    (BuildingKind::Stable, 4.2),
    (BuildingKind::Smithy, 5.5),
    (BuildingKind::Workshop, 9.0),
];
const GOODS_IN: [Good; 5] = [Good::Food, Good::Wood, Good::Stone, Good::Gold, Good::Arms];

pub fn add(app: &mut App) {
    app.edit_schedule(SimSchedule, |s| {
        s.add_systems((fight, town).chain().after(SimSet::Fight).before(SimSet::Work));
    });
}

pub fn minute(world: &World) -> f64 {
    world.resource::<Tick>().0 as f64 / 1200.0
}

fn running(world: &World) -> bool {
    world.resource::<Match>().phase == Phase::Running
}

/// Goods per minute an average town makes at minute `m`.
fn income(m: f64) -> [f64; 5] {
    let grown = m.min(16.0);
    let arms = if m < 1.5 { 0.0 } else { 14.0 + 1.0 * grown };
    [80.0 + 10.0 * grown, 70.0 + 4.0 * grown, 45.0 + 3.0 * grown, 30.0 + 4.0 * grown, arms]
}

fn town(world: &mut World) {
    let tick = world.resource::<Tick>().0;
    if !tick.is_multiple_of(20) || !running(world) {
        return;
    }
    let lay = Lay::read(world);
    let m = minute(world);
    world.resource_scope(|world, mut towns: Mut<Towns>| {
        for t in &mut towns.0 {
            let Some(side) = lay.side(t.player).filter(|s| !s.fallen) else { continue };
            let Some(seat) = side.seat else { continue };
            let foes: Fx = lay.near(seat.at, fx!("20")).filter(|b| b.team != side.team).map(|b| b.strength).sum();
            // Fields stand empty while an enemy walks among them, and a realm
            // without its town lives on what the country sends.
            let beset = if foes > lay.strength_near(side.team, seat.at, fx!("20")) { 0.4 } else { 1.0 };
            let homeless = if keep_of(&lay, t.player).is_none() { 0.35 } else { 1.0 };
            let rates = income(m);
            let mut gained = Goods::NONE;
            for (n, &good) in GOODS_IN.iter().enumerate() {
                t.purse[n] += rates[n] / 60.0 * t.worth * beset * homeless;
                let whole = t.purse[n].floor();
                t.purse[n] -= whole;
                gained.add(good, whole as i32);
            }
            if let Some(mut stock) = get_mut::<Treasury>(world, t.player) {
                stock.0.add_all(&gained);
            }
            if let Some(&(kind, when)) = HALLS.get(t.halls)
                && m >= when / t.worth
            {
                t.halls += 1;
                raise_near(world, t.player, kind, seat.at, 24);
            }
        }
    });
    enlarge_keeps(world, &lay, m);
    muster(world, &lay);
    refill(world, &lay, tick);
}

pub fn keep_of(lay: &Lay, player: u64) -> Option<u64> {
    lay.posts.iter().find(|p| p.owner == player && p.kind == BuildingKind::Keep).map(|p| p.id)
}

/// The nearest ground to `at` that takes this building, if any does.
pub fn raise_near(world: &mut World, player: u64, kind: BuildingKind, at: V2, reach: i32) -> Option<u64> {
    let home = Tile::under(at);
    let mut spots: Vec<Tile> = (-reach..=reach)
        .step_by(2)
        .flat_map(|dy| (-reach..=reach).step_by(2).map(move |dx| home.step(dx, dy)))
        .collect();
    spots.sort_by_key(|t| (dist2(t.centre(), at), *t));
    let def = structure_def(kind);
    let free = |world: &World, t: Tile| {
        let (map, works) = (world.resource::<Map>(), world.resource::<Works>());
        placement::covered(kind, t, 0).all(|t| map.buildable(t) && works.cell(t).is_none())
            && map.connected(Domain::Land, at, t.centre())
    };
    let spot = spots.into_iter().find(|&t| free(world, t))?;
    debug_assert!(def.hp > 0);
    Some(setup::raise_piece(world, player, kind, spot, 0, 1))
}

fn enlarge_keeps(world: &mut World, lay: &Lay, m: f64) {
    for side in lay.sides.iter().filter(|s| !s.fallen) {
        let Some(keep) = keep_of(lay, side.id) else { continue };
        let level = get::<Building>(world, keep).map_or(3, |b| b.level);
        let (when, price) = match level {
            1 => (4.0, Goods::of(&[(Good::Wood, 200), (Good::Stone, 200)])),
            2 => (12.0, Goods::of(&[(Good::Stone, 300), (Good::Gold, 150)])),
            _ => continue,
        };
        if m < when || !get_mut::<Treasury>(world, side.id).is_some_and(|mut t| t.0.pay(&price)) {
            continue;
        }
        if let Some(mut b) = get_mut::<Building>(world, keep) {
            b.level += 1;
        }
    }
}

fn muster(world: &mut World, lay: &Lay) {
    let mut yards: Vec<(u64, u64, V2)> = world
        .query::<(&GameId, &Owner, &Building, &Yard)>()
        .iter(world)
        .filter(|(_, _, _, y)| !y.queue.is_empty())
        .map(|(id, o, b, _)| (id.0, o.0, b.centre()))
        .collect();
    yards.sort_unstable_by_key(|y| y.0);
    for (id, owner, at) in yards {
        if lay.side(owner).is_none_or(|s| s.fallen) {
            continue;
        }
        let mut yard = get_mut::<Yard>(world, id).expect("listed above");
        let first = &mut yard.queue[0];
        first.done += Fx::ONE;
        let def = company_def(first.kind);
        if first.done < def.raise_secs {
            continue;
        }
        let kind = yard.queue.remove(0).kind;
        let door = at.add(V2::new(Fx::ZERO, fx!("3")));
        setup::raise_company(world, owner, kind, usize::from(def.men), door, 0);
    }
}

/// One man back every 4 s for companies resting at a store of their own.
fn refill(world: &mut World, lay: &Lay, tick: u64) {
    if !tick.is_multiple_of(80) {
        return;
    }
    for b in lay.bands.iter().filter(|b| b.owner != 0 && !b.broken && b.halted) {
        let c = get::<Company>(world, b.id).expect("listed above").clone();
        let home = lay.posts.iter().any(|p| p.owner == b.owner && dist2(p.at, b.at) <= fx!("144"));
        if !home || b.men >= i32::from(c.size) || foe_near(lay, b, fx!("16")) {
            continue;
        }
        let def = company_def(b.kind);
        let price = def.price.share(6, 10 * i32::from(def.men));
        if !get_mut::<Treasury>(world, b.owner).is_some_and(|mut t| t.0.pay(&price)) {
            continue;
        }
        let soldier = Soldier { kind: b.kind, slot: b.men as u8, cooldown: 0, target: 0 };
        let at = world.resource::<Map>().nearest_open(def.domain, b.at, 6).unwrap_or(b.at);
        spawn(world, (Owner(b.owner), Member(b.id), soldier, Body::at(at, 0), Health::full(def.hp)));
    }
}

fn foe_near(lay: &Lay, b: &Band, reach: Fx) -> bool {
    lay.near(b.at, reach).any(|f| f.team != b.team)
}

/// Share of itself a company takes off its equal in a second of fighting.
const BLEED: f64 = 0.012;

/// What a company is worth in a fight, the same for its like on either side, so
/// that no win here is owed to the real companies' numbers.
fn worth(kind: CompanyKind) -> f64 {
    let def = company_def(kind);
    match def.role {
        Role::Engine => 0.1,
        Role::Horse if def.armor == ArmorClass::Mail => 1.4,
        Role::Horse => 0.8,
        _ if kind == CompanyKind::Levy => 0.6,
        _ => 1.0,
    }
}

fn fight(world: &mut World) {
    let tick = world.resource::<Tick>().0;
    if !tick.is_multiple_of(4) || !running(world) {
        return;
    }
    let lay = Lay::read(world);
    let mut blows: Vec<(usize, f64, u64)> = Vec::new();
    for b in lay.bands.iter().filter(|b| !b.broken && b.kind != CompanyKind::Barge) {
        let def = company_def(b.kind);
        let reach = def.range.max(fx!("2.5")) + fx!("2.5");
        let engine = def.role == Role::Engine;
        if tick.is_multiple_of(20) && (engine || !foe_near(&lay, b, fx!("12"))) {
            batter(world, &lay, b);
        }
        let foe = lay
            .bands
            .iter()
            .enumerate()
            .filter(|(_, f)| f.team != b.team && dist2(f.at, b.at) <= reach * reach)
            .min_by_key(|(_, f)| (dist2(f.at, b.at), f.id));
        let blow = worth(b.kind) * b.strength.to_num::<f64>();
        if let Some((n, f)) = foe {
            let luck = 0.7 + 0.6 * world.resource_mut::<Dice>().roll();
            let sheltered = lay.posts.iter().any(|p| {
                p.kind == BuildingKind::Keep && p.owner == f.owner && dist2(p.at, f.at) <= fx!("144")
            }) || f.owner == 0;
            // The City has a wall of sorts, and whoever holds it stands behind it.
            let walled = lay.city().is_some_and(|c| c.1 == f.owner && dist2(c.2.at.centre(), f.at) <= fx!("144"));
            let cover = match (sheltered, walled) {
                (true, _) => 0.55,
                (_, true) => 0.8,
                _ => 1.0,
            };
            // Running men are cut down.
            let chase = if f.broken { 1.6 } else { 1.0 };
            let nerve: f64 = get::<Nerve>(world, b.id).map_or(1.0, |n| n.now.to_num::<f64>() / 100.0);
            let spirit = 0.7 + 0.3 * nerve;
            let target = company_def(f.kind);
            let whole = f64::from(target.men) * f64::from(target.hp) / worth(f.kind).max(0.6);
            blows.push((n, blow * BLEED * 0.2 * whole * luck * cover * chase * spirit, b.owner));
        }
    }
    for (n, harm, by) in blows {
        wound(world, &lay, &lay.bands[n], harm, by, tick);
    }
    if tick.is_multiple_of(20) {
        steady(world, &lay, tick);
    }
}

/// A second of work on an enemy camp or seat.
fn batter(world: &mut World, lay: &Lay, b: &Band) {
    let post = lay.posts.iter().find(|p| {
        lay.team(p.owner) != b.team
            && lay.side(p.owner).is_some_and(|s| !s.fallen)
            && matches!(p.kind, BuildingKind::Keep | BuildingKind::Camp)
            && dist2(p.at, b.at) <= fx!("36")
    });
    let Some(p) = post else { return };
    let engine = company_def(b.kind).role == Role::Engine;
    // Left alone, a ram and six companies have a Keep in a minute and a half,
    // and one company burns a camp in two.
    let blow = match (engine, p.kind) {
        (true, _) => 28.0,
        (false, BuildingKind::Keep) => 2.5 * b.strength.to_num::<f64>(),
        (false, _) => 7.0 * b.strength.to_num::<f64>(),
    };
    let Some(mut h) = get_mut::<Health>(world, p.id) else { return };
    h.hp -= blow.ceil() as i32;
    if h.hp <= 0 {
        despawn(world, p.id);
        world.resource_mut::<Chronicle>().0.push(Event::Razed { building: p.id, owner: p.owner });
    }
}

fn wound(world: &mut World, lay: &Lay, b: &Band, harm: f64, by: u64, tick: u64) {
    if get::<Company>(world, b.id).is_none() {
        return;
    }
    let size = i32::from(get::<Company>(world, b.id).expect("just seen").size);
    let mut harm = harm.round() as i32;
    let mut dead = 0;
    for (soldier, man) in commands::men_of(world, b.id).into_iter().rev() {
        let mut h = world.get_mut::<Health>(man).expect("a man has health");
        let taken = harm.min(h.hp);
        h.hp -= taken;
        harm -= taken;
        if h.hp > 0 {
            break;
        }
        let at = world.get::<Body>(man).expect("a man stands somewhere").pos;
        despawn(world, soldier);
        dead += 1;
        world.resource_mut::<Chronicle>().0.push(Event::Fell { soldier, company: b.id, at });
        if harm == 0 {
            break;
        }
    }
    let has = |boon| {
        get::<Council>(world, b.owner).zip(get::<Realm>(world, b.owner)).is_some_and(|(c, r)| c.has(r.faction, boon))
    };
    let resolve = cause::resolve_with(b.kind, has);
    let left = b.men - dead;
    let mut n = get_mut::<Nerve>(world, b.id).expect("a company has nerve");
    n.last_blow = tick;
    n.now = (n.now - loss_per_man(size, resolve) * i64::from(dead)).max(Fx::ZERO);
    let breaks = !n.broken && n.now < NERVE_BREAK;
    if breaks {
        n.broken = true;
        n.breaks += 1;
    }
    let spent = left * 4 <= size || n.breaks >= 3;
    if spent {
        shatter(world, lay, b, by);
    } else if breaks {
        world.resource_mut::<Chronicle>().0.push(Event::Broke { company: b.id });
        flee(world, lay, b, tick);
        for f in lay.near(b.at, fx!("14")).filter(|f| f.owner == b.owner && f.id != b.id) {
            let vowed = get::<Cause>(world, f.owner).is_some_and(|c| c.under(Call::Vow, tick));
            if let Some(mut n) = get_mut::<Nerve>(world, f.id).filter(|_| !vowed) {
                n.now = (n.now - fx!("12")).max(Fx::ZERO);
            }
        }
    }
}

fn shatter(world: &mut World, lay: &Lay, b: &Band, by: u64) {
    let commander = {
        let mut q = world.query::<(Entity, &Owner, &Commander)>();
        q.iter(world).find(|(_, o, c)| o.0 == b.owner && c.with == b.id && c.fate == Fate::Free).map(|(e, ..)| e)
    };
    if let Some(e) = commander
        && lay.strength_near(b.team, b.at, fx!("12")) < fx!("2")
        && world.resource_mut::<Dice>().roll() < 0.4
    {
        let until = world.resource::<Tick>().0 + 180 * TICKS_PER_SECOND;
        let mut c = world.get_mut::<Commander>(e).expect("found above");
        (c.fate, c.with, c.goal) = (Fate::Captive { until }, 0, None);
        world.resource_mut::<Chronicle>().0.push(Event::CommanderDown { player: b.owner, by });
    }
    for (id, _) in commands::men_of(world, b.id) {
        despawn(world, id);
    }
    despawn(world, b.id);
    world.resource_mut::<Chronicle>().0.push(Event::Shattered { company: b.id });
}

fn flee(world: &mut World, lay: &Lay, b: &Band, tick: u64) {
    let goal = lay
        .posts
        .iter()
        .filter(|p| p.owner == b.owner)
        .min_by_key(|p| (dist2(p.at, b.at), p.id))
        .map_or(b.at, |p| p.at);
    let goal = world.resource::<Map>().nearest_open(Domain::Land, goal, 8).unwrap_or(b.at);
    if let Some(mut o) = get_mut::<Orders>(world, b.id) {
        let mut order = Order::stand(goal, 0, tick);
        order.task = Task::Withdraw;
        *o = Orders::stand(order);
    }
}

/// Nerve comes back away from the enemy.
fn steady(world: &mut World, lay: &Lay, tick: u64) {
    for b in &lay.bands {
        let near = foe_near(lay, b, fx!("14"));
        let Some(mut n) = get_mut::<Nerve>(world, b.id) else { continue };
        if tick < n.last_blow + 100 || n.now >= NERVE_MAX {
            continue;
        }
        n.now = (n.now + Fx::from_num(2)).min(NERVE_MAX);
        if n.broken && n.now >= NERVE_RALLY && !near {
            n.broken = false;
            world.resource_mut::<Chronicle>().0.push(Event::Rallied { company: b.id });
        }
    }
}
