//! Courage. A company fights until its nerve goes, runs, and may come back.

use super::council::{door, holds};
use super::fight::{Shock, Shocks};
use super::roster::Roster;
use super::sites::Lay;
use crate::*;
use saladin_sim::cause::resolve_with;
use saladin_sim::nerve::*;
use saladin_sim::supply::nerve_ceiling;
use saladin_sim::{
    Boon, Call, CompanyKind, Domain, Faction, Fx, Order, Shape, Standard, Trait, company_def, dist2, fx,
};

/// Seconds between two runs.
const BEAT: Fx = fx!("0.2");
/// When a captive may be bought back, and for how much.
const RANSOM_AFTER: u64 = 90 * TICKS_PER_SECOND;
const RANSOM: i32 = 150;

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems((waver, come_home).chain().in_set(super::Blows::Nerve));
}

fn within(a: V2, b: V2, reach: Fx) -> bool {
    dist2(a, b) <= reach * reach
}

fn waver(world: &mut World, mut roster: Local<Roster>) {
    let tick = world.resource::<Tick>().0;
    roster.call(world);
    let shocks = std::mem::take(&mut *world.resource_mut::<Shocks>());
    let bands = &roster.bands;
    let crosses: Vec<(u8, V2, Faction)> = bands
        .iter()
        .filter(|b| world.get::<Company>(b.entity).is_some_and(|c| c.standard == Standard::Preacher))
        .filter_map(|b| Some((b.team, b.middle, get::<Realm>(world, b.owner)?.faction)))
        .collect();
    let lords: Vec<(u8, V2, Fx)> = roster.men[roster.leaders..]
        .iter()
        .map(|m| {
            let relic = world.get::<Owner>(m.entity).is_some_and(|o| holds(world, o.0, Boon::TrueCross));
            (m.team, m.body.pos, if relic { RELIC_REACH } else { LEADER_REACH })
        })
        .collect();
    let mut running: Vec<(u8, u64, V2)> = Vec::new();
    let mut gone: Vec<u64> = Vec::new();
    let mut told: Vec<Event> = Vec::new();
    let mut new: Vec<(Entity, Nerve)> = Vec::with_capacity(bands.len());

    for band in bands {
        let e = band.entity;
        let (Some(&old), Some(company), Some(&supply), Some(orders)) = (
            world.get::<Nerve>(e),
            world.get::<Company>(e),
            world.get::<Supply>(e),
            world.get::<Orders>(e),
        ) else {
            continue;
        };
        let resolve = resolve_with(band.kind, |boon| holds(world, band.owner, boon));
        let mut n = old;
        let shock = shocks.of.iter().find(|s| s.company == band.id).copied().unwrap_or(Shock::default());
        // Caught fighting in a column, every shock tells more.
        let mut feel = if orders.now.shape == Shape::Column { fx!("1.5") } else { Fx::ONE };
        if crosses.iter().any(|c| c.0 == band.team && c.2 == Faction::Crusader && within(c.1, band.middle, fx!("8"))) {
            feel *= fx!("0.75");
        }
        if shock.struck || shock.dead > 0 {
            n.last_blow = tick;
        }
        n.now -= loss_per_man(i32::from(company.size), resolve) * i64::from(shock.dead) * feel;
        let rested = |since: u64| since == 0 || tick >= since + SHOCK_REST;
        if shock.flank && rested(n.flanked_at) {
            n.now -= if shock.rear { TAKEN_IN_REAR } else { FLANKED } / resolve * feel;
            n.flanked_at = tick;
        }
        if shock.ridden && rested(n.ridden_at) {
            n.now -= RIDDEN_DOWN / resolve * feel;
            n.ridden_at = tick;
        }
        let fallen = shocks.leaders.iter().filter(|l| l.0 == band.team && within(l.1, band.middle, LOSS_REACH));
        n.now -= LEADER_LOST * fallen.count() as i64;

        // Behind his own walls a man gets his breath back, whoever stands outside.
        let foe_near = |reach: Fx| {
            bands.iter().any(|b| {
                b.team != band.team
                    && within(b.middle, band.middle, reach + b.spread)
                    && !super::fight::walled_off(world, b.team, b.middle, band.middle)
            })
        };
        if tick >= n.last_blow + BREATHER || n.last_blow == 0 {
            let led = lords.iter().any(|l| l.0 == band.team && within(l.1, band.middle, l.2));
            let imam = crosses.iter().any(|c| c.0 == band.team && c.2 == Faction::Ayyubid && within(c.1, band.middle, fx!("10")));
            let mut mends = MENDS * BEAT;
            mends *= if led { fx!("2") } else { Fx::ONE };
            mends *= if imam { fx!("1.5") } else { Fx::ONE };
            n.now += mends;
        }
        n.now = n.now.clamp(Fx::ZERO, nerve_ceiling(supply.thirst, supply.fed));

        let men = (band.to - band.from) as i32;
        if !n.broken && n.now < breaks_at(saladin_sim::hash2_u32(band.id as i32, i32::from(n.breaks), world.resource::<Map>().digest() as u32) % 21) {
            let again = n.breaks > 0 && tick < n.broke_at + SHATTER_WITHIN;
            n.breaks = n.breaks.saturating_add(1);
            (n.broken, n.broke_at) = (true, tick);
            running.push((band.team, band.id, band.middle));
            told.push(Event::Broke { company: band.id });
            if again || men * 4 < i32::from(company.size) {
                gone.push(band.id);
            }
        } else if n.broken && n.now >= NERVE_RALLY && !foe_near(SAFE_FROM) {
            n.broken = false;
            told.push(Event::Rallied { company: band.id });
        }
        new.push((e, n));
    }

    // Indoors nobody can get at them.
    let mut all = world.query_filtered::<(&GameId, &Supply, &mut Nerve), With<Company>>();
    for (id, supply, mut n) in all.iter_mut(world) {
        let most = nerve_ceiling(supply.thirst, supply.fed);
        if bands.binary_search_by_key(&id.0, |b| b.id).is_err() && n.now < most {
            n.now = (n.now + MENDS * BEAT * 2).min(most);
            n.broken &= n.now < NERVE_RALLY;
        }
    }

    // Those who saw friends run are shaken too, on the same tick and only once
    // removed: a panic spreads over ticks, not all at a stroke.
    for (band, (_, n)) in bands.iter().zip(&mut new) {
        if get::<Cause>(world, band.owner).is_some_and(|c| c.under(Call::Vow, tick)) {
            continue;
        }
        let steady = world.get::<Company>(band.entity).is_some_and(|c| c.trait_ == Some(Trait::Steady));
        for r in running.iter().filter(|r| r.0 == band.team && r.1 != band.id) {
            if n.broken || !within(r.2, band.middle, DREAD_REACH) {
                continue;
            }
            if tick >= n.dread_at + DREAD_REST {
                (n.dread, n.dread_at) = (0, tick);
            }
            if n.dread < 2 {
                n.dread += 1;
                n.now = (n.now - if steady { FRIENDS_RUN / 2 } else { FRIENDS_RUN }).max(Fx::ZERO);
            }
        }
    }
    for (e, n) in new {
        let Some(mut nerve) = world.get_mut::<Nerve>(e) else { continue };
        let (rallied, broke) = (nerve.broken && !n.broken, !nerve.broken && n.broken);
        if *nerve != n {
            *nerve = n;
        }
        if (rallied || broke)
            && let Some(route) = world.get::<Route>(e)
        {
            // Old orders are forgotten in flight; he who rallies stands where he is.
            let stand = Order::stand(route.anchor, route.heading, tick);
            world.entity_mut(e).insert(Orders::stand(stand));
            if broke && let Some(mut d) = world.get_mut::<DrillState>(e) {
                (d.drill, d.until) = (saladin_sim::Drill::None, 0);
            }
        }
    }
    world.resource_mut::<Chronicle>().0.append(&mut told);
    for company in gone {
        scatter(world, company);
    }
    *world.resource_mut::<Shocks>() = shocks;
}

/// Men near a leader who was taken away from them lose heart.
pub(super) fn mourn(world: &mut World, team: u8, at: V2) {
    let lay = Lay::read(world);
    for b in lay.bands.iter().filter(|b| b.team == team && within(b.at, at, LOSS_REACH)) {
        if let Some(mut n) = get_mut::<Nerve>(world, b.id) {
            n.now = (n.now - LEADER_LOST).max(Fx::ZERO);
        }
    }
}

/// A shattered company leaves the field. Every second man finds his way home and
/// takes up a tool again, and every one of a levy called out by preachers.
fn scatter(world: &mut World, company: u64) {
    let Some(&Owner(player)) = get::<Owner>(world, company) else { return };
    world.resource_mut::<Chronicle>().0.push(Event::Shattered { company });
    let men = commands::men_of(world, company);
    let kind = get::<Company>(world, company).map(|c| c.kind);
    let foot = kind.is_some_and(|k| company_def(k).domain == Domain::Land);
    let called = kind == Some(CompanyKind::Levy) && holds(world, player, Boon::Preaching);
    let home = commands::refuge(world, player, men.first().and_then(|m| world.get::<Body>(m.1)).map_or(V2::ZERO, |b| b.pos))
        .and_then(|p| world.resource::<Map>().nearest_open(Domain::Land, p, 12));
    let back = if called { men.len() } else { men.len() / 2 };
    for (id, _) in &men {
        despawn(world, *id);
    }
    despawn(world, company);
    if let Some(home) = home.filter(|_| foot) {
        for _ in 0..back {
            setup::spawn_settler(world, player, home);
        }
    }
    if let Some(mut t) = get_mut::<Tally>(world, player) {
        t.lost += (men.len() - back) as u32;
        t.shattered += 1;
    }
}

/// Captive commanders are ransomed as soon as there is money for it, and let go
/// in the end without.
fn come_home(world: &mut World) {
    let tick = world.resource::<Tick>().0;
    let mut held: Vec<(u64, u64, u64)> = world
        .query::<(&GameId, &Owner, &Commander)>()
        .iter(world)
        .filter_map(|(id, o, c)| match c.fate {
            Fate::Captive { until } => Some((id.0, o.0, until)),
            Fate::Free => None,
        })
        .collect();
    held.sort_unstable();
    for (id, player, until) in held {
        if tick + super::fight::CAPTIVITY < until + RANSOM_AFTER {
            continue;
        }
        let lay = Lay::read(world);
        let seat = lay.side(player).filter(|s| !s.fallen).and_then(|s| door(world, s));
        let Some(home) = seat else { continue };
        let price = saladin_sim::Goods::of(&[(saladin_sim::Good::Gold, RANSOM)]);
        let paid = tick < until && get_mut::<Treasury>(world, player).is_some_and(|mut t| t.0.pay(&price));
        if !paid && tick < until {
            continue;
        }
        world.resource_mut::<Chronicle>().0.push(Event::CommanderHome { player, ransom: if paid { RANSOM } else { 0 } });
        let Some(e) = entity(world, id) else { continue };
        world.entity_mut(e).insert((
            Commander::default(),
            Health::full(setup::COMMANDER_HP),
            Body::at(home, 0),
            Route { anchor: home, arrived: true, ..Route::default() },
        ));
    }
}
