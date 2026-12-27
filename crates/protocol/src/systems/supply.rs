//! Bread and water: how far a company has gone from what feeds it.

use super::sites::Lay;
use crate::*;
use saladin_sim::companies::Role;
use saladin_sim::mood::{DESERT_AFTER, DESERT_SECS, GARRISON_HUNGERS};
use saladin_sim::supply::{self, WELL_RADIUS, company_bill, due, nerve_ceiling, ration, strain};
use saladin_sim::water::{DRINK, DRINK_REACH, Springs, THIRST_MAX, aridity, thirst_rate};
use saladin_sim::{
    Boon, BuildingKind, Call, Domain, Drill, Faction, Fx, Good, SiteKind, Task, Tile, company_def, dist, dist2, hostile,
};

/// Seconds between two turns of this system.
const TURN: i64 = 2;

/// Fresh water of the ground in play, read off it once.
#[derive(Resource)]
struct Wells {
    ground: u64,
    springs: Springs,
}

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(
        provision
            .after(SimSet::Campaign)
            .before(SimSet::Economy)
            .run_if(super::every(40))
            .run_if(super::running),
    );
}

/// One company's needs this turn.
struct Need {
    id: u64,
    owner: u64,
    supply: Supply,
    bill: Fx,
}

fn provision(world: &mut World) {
    let map = world.resource::<Map>().clone();
    if world.get_resource::<Wells>().is_none_or(|w| w.ground != map.digest()) {
        world.insert_resource(Wells { ground: map.digest(), springs: Springs::of(&map) });
    }
    let lay = Lay::read(world);
    let watered = world.resource::<Match>().rules.has(Rules::WATER);
    let mut needs: Vec<Need> = Vec::with_capacity(lay.bands.len());
    for b in lay.bands.iter().filter(|b| b.owner != 0 && company_def(b.kind).domain == Domain::Land) {
        let Some(side) = lay.side(b.owner) else { continue };
        let Some(e) = entity(world, b.id) else { continue };
        let (Some(&old), Some(c), Some(cause), Some(council)) =
            (world.get::<Supply>(e), world.get::<Company>(e), get::<Cause>(world, b.owner), get::<Council>(world, b.owner))
        else {
            continue;
        };
        let besieged = shut_in(world, b.id);
        let (source, gap) = match besieged {
            Some(_) => (0, None),
            None => nearest(&lay, b.owner, b.at),
        };
        let pull = gap.map_or(supply::MAX_STRAIN, |d| strain(d, supply::radius(side.faction)));
        let thirst = if !watered || cause.under(Call::WaterTrain, lay.tick) {
            Fx::ZERO
        } else if afloat(world, b.id) {
            // There are casks aboard.
            old.thirst
        } else {
            let cover = map.tile(Tile::under(b.at)).cover;
            let drinks = match besieged {
                Some(cistern) => cistern,
                None => world.resource::<Wells>().springs.near(b.at) || cistern_near(&lay, side.team, b.at),
            };
            let rate = if drinks {
                -DRINK
            } else {
                // Behind a wall with the gates shut any country is dry.
                let dry = aridity(cover).max(i32::from(besieged.is_some()));
                thirst_rate(dry, runs(world, e), side.faction == Faction::Ayyubid)
            };
            (old.thirst + rate * TURN).clamp(Fx::ZERO, THIRST_MAX)
        };
        let clans = council.has(side.faction, Boon::TurkmenClans);
        let bill = company_bill(b.kind, b.men, pull, thirst, side.faction, c.trait_, clans);
        // A cart cannot be sent to men who are shut in, and those at home eat
        // while the town does.
        let starves = get::<Famine>(world, b.owner).is_some_and(|f| f.0 >= GARRISON_HUNGERS);
        let fed = if besieged.is_some() || starves && gap.is_some() { Fx::ZERO } else { Fx::ONE };
        needs.push(Need {
            id: b.id,
            owner: b.owner,
            supply: Supply { source, strain: pull, fed, thirst },
            bill: if besieged.is_some() { Fx::ZERO } else { bill },
        });
    }
    let turn = lay.tick / 40;
    for side in &lay.sides {
        let bill: Fx = needs.iter().filter(|n| n.owner == side.id).map(|n| n.bill).sum();
        if bill <= Fx::ZERO {
            continue;
        }
        let Some(mut t) = get_mut::<Treasury>(world, side.id) else { continue };
        // What the mills have not got to goes to the camps as it is.
        let larder = [Good::Food, Good::Flour, Good::Grain];
        let all: i32 = larder.iter().map(|&g| t.0.get(g)).sum();
        let share = ration(Fx::from_num(all), bill);
        let mut owed = due(bill, turn).min(all);
        for good in larder {
            let from = owed.min(t.0.get(good));
            t.0.add(good, -from);
            owed -= from;
        }
        needs.iter_mut().filter(|n| n.owner == side.id && n.bill > Fx::ZERO).for_each(|n| n.supply.fed = share);
    }
    for n in &needs {
        let Some(e) = entity(world, n.id) else { continue };
        if let Some(mut s) = world.get_mut::<Supply>(e)
            && *s != n.supply
        {
            *s = n.supply;
        }
        let most = nerve_ceiling(n.supply.thirst, n.supply.fed);
        if let Some(mut nerve) = world.get_mut::<Nerve>(e)
            && nerve.now > most
        {
            nerve.now = most;
        }
        let turns = DESERT_SECS / TURN as u64;
        let wasted = get::<Famine>(world, n.owner).is_some_and(|f| f.0 >= DESERT_AFTER);
        if wasted && n.supply.fed < supply::HUNGRY && (turn + n.id).is_multiple_of(turns) {
            slip_away(world, n.id);
        }
    }
}

/// The rearmost man of a starving company goes home. The last few stay with the
/// standard.
fn slip_away(world: &mut World, company: u64) {
    let men = commands::men_of(world, company);
    let eats = get::<Company>(world, company).is_some_and(|c| company_def(c.kind).role != Role::Engine);
    if eats && men.len() > saladin_sim::companies::COMPANY_MIN
        && let Some(&(man, _)) = men.last()
    {
        despawn(world, man);
    }
}

/// Whether a company sits in a place under siege, and if so whether that place
/// has a cistern.
fn shut_in(world: &World, company: u64) -> Option<bool> {
    let (_, front) = commands::men_of(world, company).into_iter().next()?;
    let host = world.get::<Housed>(front)?.host;
    get::<Siege>(world, host)?;
    let kind = get::<Building>(world, host).map(|b| b.kind);
    Some(matches!(kind, None | Some(BuildingKind::Keep | BuildingKind::GreatTower)))
}

fn afloat(world: &World, company: u64) -> bool {
    let front = commands::men_of(world, company).into_iter().next();
    let host = front.and_then(|(_, e)| world.get::<Housed>(e)).map(|h| h.host);
    host.is_some_and(|h| get::<Company>(world, h).is_some())
}

/// The own store or linked well that feeds a company best, and how far off it
/// is on the scale of a store.
fn nearest(lay: &Lay, owner: u64, at: V2) -> (u64, Option<Fx>) {
    let radius = lay.side(owner).map_or(supply::SUPPLY_RADIUS, |s| supply::radius(s.faction));
    let team = lay.team(owner);
    let stores = lay
        .posts
        .iter()
        .filter(|p| p.owner == owner && p.kind != BuildingKind::Market)
        .map(|p| (dist(p.at, at), p.id));
    let wells = lay
        .sites
        .iter()
        .filter(|s| s.1 != 0 && s.2.kind == SiteKind::Well && s.2.linked && !hostile(lay.team(s.1), team))
        .map(|s| (dist(s.2.at.centre(), at) + radius - WELL_RADIUS, s.0));
    match stores.chain(wells).min() {
        Some((d, id)) => (id, Some(d)),
        None => (0, None),
    }
}

/// Seats, camps and town wells of one's own side, the City for whoever holds it, and any well
/// an enemy does not.
fn cistern_near(lay: &Lay, team: u8, at: V2) -> bool {
    let close = |p: V2| dist2(p, at) <= DRINK_REACH * DRINK_REACH;
    let ours = |owner: u64| owner != 0 && !hostile(lay.team(owner), team);
    lay.posts.iter().any(|p| {
        matches!(p.kind, BuildingKind::Keep | BuildingKind::Camp) && ours(p.owner) && close(p.at)
    }) || lay.wells.iter().any(|w| ours(w.owner) && close(w.at))
        || lay.sites.iter().any(|(_, owner, s)| {
        let open = match s.kind {
            SiteKind::Well => *owner == 0 || ours(*owner),
            SiteKind::City => ours(*owner),
            SiteKind::Village | SiteKind::Khan => false,
        };
        open && close(s.at.centre())
    })
}

fn runs(world: &World, company: Entity) -> bool {
    let drill = world.get::<DrillState>(company).is_some_and(|d| matches!(d.drill, Drill::Charge | Drill::Feign));
    let flees = world.get::<Nerve>(company).is_some_and(|n| n.broken);
    let withdraws =
        world.get::<Orders>(company).zip(world.get::<Route>(company)).is_some_and(|(o, r)| o.now.task == Task::Withdraw && !r.arrived);
    drill || flees || withdraws
}
