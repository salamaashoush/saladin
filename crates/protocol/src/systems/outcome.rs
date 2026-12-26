//! Cause: what each realm still has to lose, who runs out of it, and when the
//! match is over.

use super::sites::{Grip, Lay, disband};
use crate::*;
use bevy_platform::collections::HashMap;
use saladin_sim::cause::*;
use saladin_sim::supply::SUPPLY_RADIUS;
use saladin_sim::{Boon, BuildingKind, CompanyKind, Fx, SiteKind, Toll, dist2, hostile};

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(call_roll.after(SimSet::March).before(super::CastleWork).run_if(super::running));
    schedule.add_systems(judge.in_set(SimSet::Close));
}

/// Whose everything was before this tick's fighting, since the dead cannot say.
#[derive(Resource, Default)]
struct Roll {
    companies: HashMap<u64, (u64, CompanyKind)>,
    keeps: Vec<(u64, u64)>,
    /// Owners of places given up on terms this tick.
    ceded: Vec<u64>,
}

pub(super) fn call_roll(world: &mut World) {
    let mut roll = world.remove_resource::<Roll>().unwrap_or_default();
    roll.companies.clear();
    roll.keeps.clear();
    roll.ceded.clear();
    let mut companies = world.query::<(&GameId, &Owner, &Company)>();
    roll.companies.extend(companies.iter(world).map(|(id, o, c)| (id.0, (o.0, c.kind))));
    let mut keeps = world.query_filtered::<(&GameId, &Owner, &Building), With<Yard>>();
    let keep = |b: &Building| b.kind == BuildingKind::Keep && b.standing();
    roll.keeps.extend(keeps.iter(world).filter(|(_, _, b)| keep(b)).map(|(id, o, _)| (id.0, o.0)));
    roll.keeps.sort_unstable();
    for e in &world.resource::<Chronicle>().0 {
        if let Event::TermsAnswered { place, accepted: true } = *e {
            roll.ceded.extend(get::<Owner>(world, place).map(|o| o.0));
        }
    }
    world.insert_resource(roll);
}

type Bill = Vec<(u64, Toll, i32)>;

/// Charge the tick's losses, let fall whoever has nothing left, and end the
/// match when one team at most still stands, provided there were ever two.
pub(super) fn judge(world: &mut World) {
    if world.resource::<Match>().phase != Phase::Running {
        return;
    }
    let tick = world.resource::<Tick>().0;
    let campaign = world.resource::<Match>().rules.has(Rules::CAMPAIGN);
    let roll = world.remove_resource::<Roll>().unwrap_or_default();
    let lost = lost_keeps(world, &roll);
    let taken = taken_keeps(world, &roll);
    let bloody = world.resource::<Chronicle>().0.iter().any(|e| matches!(e, Event::Fell { .. }));
    let look = bloody || !lost.is_empty() || tick.is_multiple_of(20);
    let lay = look.then(|| Lay::read(world));
    if campaign {
        let mut bill = losses(world, &roll, lay.as_ref());
        bill.extend(lost.iter().map(|&p| (p, Toll::Keep, TOLL_KEEP)));
        if let Some(lay) = lay.as_ref().filter(|_| tick.is_multiple_of(20)) {
            invest(world, lay);
            keep_city(world, lay);
            if tick.is_multiple_of(40) {
                let shut = shut_up(world, lay);
                bill.extend(shut.iter().map(|&p| (p, Toll::Siege, DRAIN_SIEGE)));
                bill.extend(drain(lay, &shut));
                bill.extend(outshone(world, lay));
            }
        }
        charge(world, &bill);
        praise(world, &taken);
    }
    world.insert_resource(roll);
    if let Some(lay) = &lay {
        for player in lost {
            if let Some(seat) = lay.side(player).and_then(|s| s.seat) {
                world.resource_mut::<Chronicle>().0.push(Event::SeatMoved { player, at: seat.at });
            }
        }
    }
    fell(world, lay.as_ref(), tick);
    close(world, tick);
    if world.resource::<Match>().phase == Phase::Running {
        dissolve(world, tick);
    }
}

/// Realms whose last Keep fell or changed hands this tick.
fn lost_keeps(world: &World, roll: &Roll) -> Vec<u64> {
    let stands = |id: u64, owner: u64| {
        get::<Owner>(world, id).is_some_and(|o| o.0 == owner) && get::<Building>(world, id).is_some_and(|b| b.standing())
    };
    let mut lost: Vec<u64> = roll.keeps.iter().filter(|k| !stands(k.0, k.1)).map(|k| k.1).collect();
    lost.sort_unstable();
    lost.dedup();
    lost.retain(|&p| !roll.keeps.iter().any(|k| k.1 == p && stands(k.0, p)));
    lost
}

/// Who has taken a Keep this tick, and from whom.
fn taken_keeps(world: &World, roll: &Roll) -> Vec<(u64, u64)> {
    let team = |p: u64| get::<Realm>(world, p).map(|r| r.team);
    let now = |id: u64| get::<Owner>(world, id).map(|o| o.0).filter(|_| get::<Building>(world, id).is_some_and(|b| b.standing()));
    let taken = |&(id, from): &(u64, u64)| {
        let by = now(id).filter(|&by| by != from)?;
        team(by).zip(team(from)).filter(|&(a, b)| hostile(a, b)).map(|_| (by, from))
    };
    roll.keeps.iter().filter_map(taken).collect()
}

fn praise(world: &mut World, taken: &[(u64, u64)]) {
    for &(player, from) in taken {
        if let Some(mut c) = get_mut::<Cause>(world, player) {
            c.left += HAIL_KEEP;
        }
        let spoils = get::<Treasury>(world, from).map(|t| t.0.share(SPOILS.0, SPOILS.1)).unwrap_or_default();
        if let Some(mut t) = get_mut::<Treasury>(world, from) {
            t.0.pay(&spoils);
        }
        if let Some(mut t) = get_mut::<Treasury>(world, player) {
            t.0.add_all(&spoils);
        }
        world.resource_mut::<Chronicle>().0.push(Event::KeepHailed { player, from });
    }
}

fn losses(world: &World, roll: &Roll, lay: Option<&Lay>) -> Bill {
    let mut bill: Bill = roll.ceded.iter().map(|&p| (p, Toll::Companies, TOLL_TERMS)).collect();
    let owner = |company: u64| roll.companies.get(&company).copied().filter(|c| c.0 != 0);
    for e in &world.resource::<Chronicle>().0 {
        match *e {
            Event::Fell { company, at, .. } => {
                let Some((p, kind)) = owner(company) else { continue };
                let seat = lay.and_then(|l| l.side(p)).and_then(|s| s.seat);
                let home = seat.is_some_and(|s| dist2(s.at, at) <= SUPPLY_RADIUS * SUPPLY_RADIUS);
                bill.push((p, Toll::Dead, toll_man(kind, home)));
            }
            Event::Shattered { company } => bill.extend(owner(company).map(|(p, kind)| (p, Toll::Companies, toll_company(kind)))),
            Event::CommanderDown { player, .. } => {
                let relic = get::<Council>(world, player)
                    .zip(get::<Realm>(world, player))
                    .is_some_and(|(c, r)| c.has(r.faction, Boon::TrueCross));
                bill.push((player, Toll::Commander, if relic { TOLL_COMMANDER * 2 } else { TOLL_COMMANDER }));
            }
            _ => {}
        }
    }
    bill
}

/// Mark whose Keep has a stronger host before it than he and his friends have there.
fn invest(world: &mut World, lay: &Lay) {
    for s in lay.sides.iter().filter(|s| !s.fallen) {
        let keep = s.seat.filter(|seat| lay.posts.iter().any(|p| p.id == seat.id && p.kind == BuildingKind::Keep));
        let pressed = keep.is_some_and(|seat| {
            let near = |theirs: bool| -> Fx {
                lay.near(seat.at, BESET_REACH)
                    .filter(|b| lay.side(b.owner).is_some_and(|o| hostile(o.team, s.team) == theirs))
                    .map(|b| b.strength)
                    .sum()
            };
            let (foes, own) = (near(true), near(false));
            let lies = get::<Cause>(world, s.id).is_some_and(|c| c.besieged != 0);
            // A host that lies there is not gone when a few of its men step back.
            if lies { foes * 2 >= BESET_LEAST && foes * 2 > own } else { foes >= BESET_LEAST && foes > own }
        });
        let Some(mut c) = get_mut::<Cause>(world, s.id) else { continue };
        let on = match (pressed, c.besieged) {
            (true, 0) => {
                c.besieged = lay.tick;
                continue;
            }
            // Looked at once a second, so this comes true on one look only.
            (true, since) if lay.tick >= since + BESET_AFTER && lay.tick < since + BESET_AFTER + 20 => true,
            (false, since) if since != 0 => {
                let was = c.beset(lay.tick);
                c.besieged = 0;
                if !was {
                    continue;
                }
                false
            }
            _ => continue,
        };
        world.resource_mut::<Chronicle>().0.push(Event::Beset { player: s.id, on });
    }
}

fn shut_up(world: &World, lay: &Lay) -> Vec<u64> {
    let beset = |id: u64| get::<Cause>(world, id).is_some_and(|c| c.beset(lay.tick));
    lay.sides.iter().filter(|s| !s.fallen && beset(s.id)).map(|s| s.id).collect()
}

/// Remember who holds the City, and hail him once he has kept it.
fn keep_city(world: &mut World, lay: &Lay) {
    let Some(&(_, holder, city)) = lay.city().filter(|c| c.1 != 0) else { return };
    let Some(mut c) = get_mut::<Cause>(world, holder) else { return };
    c.city_at = lay.tick;
    if !c.hailed && lay.tick >= city.settled_at {
        c.hailed = true;
        c.left += HAIL_GAIN;
        world.resource_mut::<Chronicle>().0.push(Event::CityHailed { player: holder });
    }
}

/// What the City costs everyone this economy tick.
fn drain(lay: &Lay, shut: &[u64]) -> Bill {
    let standing = || lay.sides.iter().filter(|s| !s.fallen);
    let contested = standing().any(|s| standing().any(|o| hostile(s.team, o.team)));
    if lay.tick < CITY_OPENS || !contested {
        return Vec::new();
    }
    let open = || standing().map(|s| (s.id, Toll::Open, open_drain(lay.tick))).collect();
    let held = lay.city().filter(|c| c.1 != 0);
    if let Some((_, holder, city)) = lay.city()
        && matches!(lay.grip(*holder, city), Grip::Contested(_))
    {
        return open();
    }
    let Some(&(_, holder, site)) = held else {
        return if lay.tick >= CITY_FORSAKEN { open() } else { Vec::new() };
    };
    if shut.contains(&holder) {
        return Vec::new();
    }
    let ours = lay.team(holder);
    let country = |team: u8| {
        lay.sites.iter().filter(|s| s.1 != 0 && s.2.linked && s.2.kind != SiteKind::City && lay.team(s.1) == team).count()
    };
    let mut bill = Vec::new();
    for s in standing().filter(|s| hostile(s.team, ours)) {
        let endowed = lay.sites.iter().filter(|x| {
            x.1 == s.id && x.2.linked && x.2.grant == saladin_sim::Grant::Endowment && lay.tick >= x.2.settled_at
        });
        let (city, wide) = city_drain(site.linked, country(ours) > country(s.team), endowed.count() as i32);
        bill.extend([(s.id, Toll::City, city), (s.id, Toll::Country, wide)]);
    }
    bill
}

/// Every finished great work shames the enemies of whoever raised it.
fn outshone(world: &World, lay: &Lay) -> Bill {
    let mut bill = Vec::new();
    for g in super::great_works(world).iter().filter(|g| g.finished()) {
        if lay.side(g.owner).is_none_or(|s| s.fallen) {
            continue;
        }
        let team = lay.team(g.owner);
        bill.extend(lay.sides.iter().filter(|s| !s.fallen && hostile(s.team, team)).map(|s| (s.id, Toll::Great, DRAIN_GREAT)));
    }
    bill
}

fn charge(world: &mut World, bill: &Bill) {
    for &(player, toll, amount) in bill.iter().filter(|b| b.2 > 0) {
        if get::<Realm>(world, player).is_none_or(|r| r.fallen_at.is_some()) {
            continue;
        }
        if let Some(mut c) = get_mut::<Cause>(world, player) {
            let paid = amount.min(c.left);
            c.left -= paid;
            c.tolls[toll as usize] += paid;
        }
    }
}

/// Let fall everyone without Cause or without a seat. When nobody would be left,
/// the one with the best claim to the City is spared.
fn fell(world: &mut World, lay: Option<&Lay>, tick: u64) {
    let mut standing: Vec<(u64, u8, i32, u64, u8)> = world
        .query::<(&GameId, &Realm, &Cause)>()
        .iter(world)
        .filter(|(_, r, _)| r.fallen_at.is_none())
        .map(|(id, r, c)| (id.0, r.team, c.left, c.city_at, r.colour))
        .collect();
    standing.sort_unstable();
    let homeless = |id: u64| lay.and_then(|l| l.side(id)).is_some_and(|s| s.seat.is_none());
    let mut falling: Vec<_> = standing.iter().copied().filter(|s| s.2 <= 0 || homeless(s.0)).collect();
    let rivals = standing.iter().any(|s| hostile(s.1, standing[0].1));
    if rivals && falling.len() == standing.len() {
        let sites = |id: u64| lay.map_or(0, |l| l.sites.iter().filter(|s| s.1 == id).count());
        let best = falling.iter().max_by_key(|s| (!homeless(s.0), s.3, sites(s.0), std::cmp::Reverse(s.4)));
        let best = best.map(|s| s.0);
        falling.retain(|s| Some(s.0) != best);
    }
    for (player, ..) in falling {
        if let Some(mut r) = get_mut::<Realm>(world, player) {
            r.fallen_at = Some(tick);
        }
        world.resource_mut::<Chronicle>().0.push(Event::RealmFell { player });
    }
}

fn close(world: &mut World, tick: u64) {
    let realms: Vec<(u8, bool)> =
        world.query::<&Realm>().iter(world).map(|r| (r.team, r.fallen_at.is_none())).collect();
    let Some(first) = realms.iter().map(|r| r.0).min() else { return };
    let contested = realms.iter().any(|r| r.0 != first);
    let mut left: Vec<u8> = realms.iter().filter(|r| r.1).map(|r| r.0).collect();
    left.sort_unstable();
    left.dedup();
    if left.is_empty() || (contested && left.len() == 1) {
        let mut m = world.resource_mut::<Match>();
        (m.phase, m.winner, m.ended_at) = (Phase::Over, left.first().copied(), tick);
    }
}

/// The host of a fallen realm goes home. What it built stays where it is, and
/// what it held is anybody's.
fn dissolve(world: &mut World, tick: u64) {
    let mut fallen: Vec<u64> = world
        .query::<(&GameId, &Realm)>()
        .iter(world)
        .filter(|(_, r)| r.fallen_at == Some(tick))
        .map(|(id, _)| id.0)
        .collect();
    fallen.sort_unstable();
    for player in fallen {
        let lay = Lay::read(world);
        for b in lay.bands.iter().filter(|b| b.owner == player) {
            disband(world, b.id);
        }
        type Folk = Or<(With<Commander>, With<Caravan>, With<Settler>)>;
        let mut folk = world.query_filtered::<(&GameId, &Owner), Folk>();
        let gone: Vec<u64> = folk.iter(world).filter(|(_, o)| o.0 == player).map(|(id, _)| id.0).collect();
        gone.into_iter().for_each(|id| despawn(world, id));
        for (id, _, site) in lay.sites.iter().filter(|s| s.1 == player) {
            let Some(e) = entity(world, *id) else { continue };
            let free = Site { claimant: 0, claim: Fx::ZERO, linked: false, ..*site };
            world.entity_mut(e).insert((Owner(0), free));
        }
        let mut yards = world.query::<(&Owner, &mut Yard)>();
        yards.iter_mut(world).filter(|(o, _)| o.0 == player).for_each(|(_, mut y)| y.queue.clear());
    }
}

/// How one player ended, for the page after the battle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing {
    /// One for the winning team; allies share a place.
    pub place: u8,
    pub team: u8,
    pub player: u64,
    pub cause: i32,
    pub fallen_at: Option<u64>,
}

/// Teams in the order they finished: the last to fall first, then by the Cause
/// they have left.
pub fn standings(world: &World) -> Vec<Standing> {
    let Some(mut q) = world.try_query::<(&GameId, &Realm, &Cause)>() else { return Vec::new() };
    let mut all: Vec<Standing> = q
        .iter(world)
        .map(|(id, r, c)| Standing { place: 0, team: r.team, player: id.0, cause: c.left, fallen_at: r.fallen_at })
        .collect();
    let mut teams: Vec<(bool, u64, i32, u8)> = Vec::new();
    for s in &all {
        let stood = s.fallen_at.unwrap_or(u64::MAX);
        match teams.iter_mut().find(|t| t.3 == s.team) {
            Some(t) => (t.1, t.2) = (t.1.max(stood), t.2 + s.cause),
            None => teams.push((world.resource::<Match>().winner == Some(s.team), stood, s.cause, s.team)),
        }
    }
    teams.sort_unstable_by_key(|t| std::cmp::Reverse((t.0, t.1, t.2, std::cmp::Reverse(t.3))));
    for s in &mut all {
        s.place = teams.iter().position(|t| t.3 == s.team).map_or(0, |n| n as u8 + 1);
    }
    all.sort_unstable_by_key(|s| (s.place, s.player));
    all
}
