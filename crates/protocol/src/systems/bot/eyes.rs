//! What a bot believes. Everything it knows of others comes through here, and
//! from three places only: what its team sees now, what everybody is told, and
//! what its allies say.

use super::hand::Hand;
use crate::systems::known;
use crate::*;
use saladin_sim::mind::{Ask, Holding, Rival, SIGHTINGS, Seen, Sighting, Want};
use saladin_sim::planner::character::misjudge;
use saladin_sim::planner::odds::{Band, points};
use saladin_sim::{Fx, Role, SiteKind, V2, company_def, dist, dist2, fx};

/// Ticks for which something seen counts as being there now.
pub const FRESH: u64 = 100;
/// Belief in something below this is no belief.
const FORGET: Fx = fx!("0.06");
/// Tiles from its seat it calls near home.
pub const HOME: Fx = fx!("42");
/// Strength appearing somewhere that matters which makes it think again.
const STARTLED: Fx = fx!("0.8");
/// Tiles from his Keep within which a building belongs to the castle.
const WORKS: Fx = fx!("24");
/// Tiles from which the men of a company can be counted.
const COUNTED: Fx = fx!("14");
/// Ticks in which a count from afar comes down by one man.
const RECOUNT: u64 = 5 * TICKS_PER_SECOND;
const ASKS: usize = 6;
/// Enemies this near are the captain's business.
pub const CONTACT: Fx = fx!("16");
/// Men who are only out to look, or all that is left of a company.
const PATROL: i32 = 3;

/// Keeps what bots listen to until they think again, on the next tick.
pub fn gather(told: Res<Chronicle>, mut news: ResMut<News>) {
    let wanted = |e: &&Event| {
        matches!(
            e,
            Event::Signal { .. }
                | Event::Shattered { .. }
                | Event::SiteTaken { .. }
                | Event::RealmFell { .. }
                | Event::Razed { .. }
                | Event::Beset { .. }
                | Event::CommanderDown { .. }
        )
    };
    news.0.clear();
    news.0.extend(told.0.iter().filter(wanted));
}

/// First look round: who is in the match, which seat each of them took, and the
/// places on the map worth having. All of it is on the map in the lobby.
pub fn wake(world: &mut World, map: &Map, h: &Hand, mind: &mut Mind) {
    let mut realms: Vec<(u8, u64)> =
        world.query::<(&GameId, &Realm)>().iter(world).map(|(id, r)| (r.colour, id.0)).collect();
    realms.sort_unstable();
    for (slot, player) in realms {
        if !h.hostile(player) {
            continue;
        }
        let Some(seat) = map.seats().get(usize::from(slot)) else { continue };
        mind.wits.rivals.push(Rival {
            player,
            seat: seat.keep,
            sure: false,
            seen: 0,
            slain: Fx::ZERO,
            came_by: None,
        });
    }
    let mut sites: Vec<Holding> = world
        .query::<(&GameId, &Site)>()
        .iter(world)
        .map(|(id, s)| Holding { site: id.0, kind: s.kind, at: s.at, owner: 0, seen: 0 })
        .collect();
    sites.sort_unstable_by_key(|s| s.site);
    mind.wits.holdings = sites;
    mind.wits.persona = h.persona;
}

pub fn hear(world: &World, h: &Hand, mind: &mut Mind, heard: &[Event]) {
    let ally = |p: u64| p != h.player && !h.hostile(p);
    for &e in heard {
        match e {
            Event::Signal { from, at, kind } if ally(from) => {
                let (want, good) = match kind {
                    SignalKind::Attack => (Want::Attack, None),
                    SignalKind::Help => (Want::Help, None),
                    SignalKind::Look => (Want::Look, None),
                    SignalKind::Need(g) => (Want::Need, Some(g)),
                };
                let asks = &mut mind.wits.asks;
                asks.retain(|a| !(a.player == from && a.want == want));
                if asks.len() >= ASKS {
                    asks.remove(0);
                }
                asks.push(Ask { player: from, want, good, at, tick: h.tick, answered: false });
                mind.wits.surprised |= matches!(want, Want::Attack | Want::Help);
            }
            // Only what it was watching: a company that breaks out of sight is
            // simply not heard of again.
            Event::Shattered { company } => {
                if let Some(i) = mind.sightings.iter().position(|s| s.id == company && h.tick - s.tick <= FRESH) {
                    let s = mind.sightings.remove(i);
                    if let Some(r) = mind.wits.rivals.iter_mut().find(|r| r.player == s.owner) {
                        r.slain += Fx::ONE;
                    }
                }
            }
            Event::SiteTaken { site, by } => {
                if let Some(s) = mind.wits.holdings.iter_mut().find(|s| s.site == site)
                    && (s.kind == SiteKind::City || !h.hostile(by) || sees(world, h.team, s.at.centre()))
                {
                    (s.owner, s.seen) = (by, h.tick);
                    mind.wits.surprised = true;
                }
            }
            Event::RealmFell { player } => {
                mind.wits.rivals.retain(|r| r.player != player);
                mind.sightings.retain(|s| s.owner != player);
                mind.wits.surprised = true;
            }
            Event::CommanderDown { player, .. } if player == h.player => mind.wits.surprised = true,
            Event::Beset { player, .. } if player == h.player => mind.wits.surprised = true,
            Event::Razed { owner, .. } if owner == h.player => mind.wits.surprised = true,
            _ => {}
        }
    }
}

pub fn sees(world: &World, team: u8, at: V2) -> bool {
    world.resource::<Vision>().sees(team, at)
}

pub fn look(world: &mut World, h: &Hand, mind: &mut Mind) {
    let known = known(world, h.team);
    let tick = h.tick;
    let was = pressure(h, mind);
    let mut seen: Vec<Sighting> = Vec::new();
    let sight = |id, owner, what, at| Sighting { id, owner, what, at, tick, going: V2::ZERO, lost: false };
    for b in known.companies.iter().filter(|b| h.hostile(b.owner)) {
        seen.push(sight(b.id, b.owner, Seen::Company { kind: b.kind, men: b.men }, b.at));
    }
    for &(id, owner, at) in known.people.iter().filter(|p| h.hostile(p.1)) {
        if get::<Commander>(world, id).is_some() {
            seen.push(sight(id, owner, Seen::Commander, at));
        }
    }
    let mut wagons: Vec<(u64, u64, V2)> = world
        .query::<(&GameId, &Owner, &Body, &Caravan)>()
        .iter(world)
        .filter(|(_, o, b, _)| h.hostile(o.0) && sees(world, h.team, b.pos))
        .map(|(id, o, b, _)| (id.0, o.0, b.pos))
        .collect();
    wagons.sort_unstable_by_key(|w| w.0);
    seen.extend(wagons.into_iter().map(|(id, owner, at)| sight(id, owner, Seen::Caravan, at)));

    let vision = world.resource::<Vision>();
    for mut s in seen {
        match mind.sightings.iter_mut().find(|o| o.id == s.id) {
            Some(old) => {
                let ticks = tick - old.tick;
                if (1..=FRESH).contains(&ticks) {
                    s.going = s.at.sub(old.at).scale(Fx::from_num(20) / Fx::from_num(ticks));
                }
                // Half a company behind a hill is still a company. Only from close by
                // is a smaller number a loss and not a worse view.
                if let (Seen::Company { men: before, .. }, Seen::Company { men, .. }) = (old.what, &mut s.what)
                    && !h.bands.iter().any(|b| dist2(b.at, s.at) <= COUNTED * COUNTED)
                {
                    let gone = (tick / RECOUNT).saturating_sub(old.tick / RECOUNT);
                    *men = (*men).max(before.saturating_sub(gone.min(99) as _));
                }
                *old = s;
            }
            None => mind.sightings.push(s),
        }
    }
    for s in &mut mind.sightings {
        if s.tick != tick && !s.lost && vision.sees(h.team, s.at) {
            s.lost = true;
        }
    }
    // A wagon out of sight has driven on; nobody hunts for one by memory.
    mind.sightings.retain(|s| {
        let age = tick - s.tick;
        s.confidence(tick) > FORGET && (age <= 200 || matches!(s.what, Seen::Company { .. }))
    });
    if mind.sightings.len() > SIGHTINGS {
        mind.sightings.sort_unstable_by_key(|s| (std::cmp::Reverse(s.tick), s.id));
        mind.sightings.truncate(SIGHTINGS);
    }
    mind.sightings.sort_unstable_by_key(|s| s.id);

    for r in &mut mind.wits.rivals {
        let keep = known.buildings.iter().find(|m| m.owner == r.player && m.kind == saladin_sim::BuildingKind::Keep);
        if let Some(k) = keep {
            r.seat = saladin_sim::Tile::under(saladin_sim::placement::centre(k.kind, k.at, k.facing));
            r.sure = true;
        }
        // His outworks tell as much as the Keep itself, and are looked at from
        // where a scout comes back alive.
        let works = known.buildings.iter().filter(|m| m.owner == r.player).any(|m| {
            let at = saladin_sim::placement::centre(m.kind, m.at, m.facing);
            dist2(at, r.seat.centre()) <= WORKS * WORKS && vision.sees(h.team, at)
        });
        if works && r.sure || vision.sees(h.team, r.seat.centre()) {
            r.seen = tick;
        }
    }
    for s in &mut mind.wits.holdings {
        let mine = get::<Owner>(world, s.site).map_or(0, |o| o.0);
        if s.kind == SiteKind::City || !h.hostile(mine) && mine != 0 || vision.sees(h.team, s.at.centre()) {
            mind.wits.surprised |= s.owner != mine && s.owner == h.player;
            (s.owner, s.seen) = (mine, tick);
        } else if s.owner == h.player || h.allies().any(|a| a == s.owner) {
            // We know when we have lost something of ours, not to whom.
            (s.owner, s.seen) = (0, 0);
            mind.wits.surprised = true;
        }
    }
    mind.wits.asks.retain(|a| tick - a.tick < 90 * TICKS_PER_SECOND);
    let now = pressure(h, mind);
    if now > was.max(mind.wits.near) + STARTLED {
        mind.wits.surprised = true;
        // Whoever came this way once is looked for on the same side again.
        let first = mind
            .sightings
            .iter()
            .filter(|s| s.tick == tick && matches!(s.what, Seen::Company { .. }) && dist2(s.at, h.seat) <= HOME * HOME)
            .max_by_key(|s| (dist2(s.at, h.seat), s.id));
        if let Some((owner, at)) = first.map(|s| (s.owner, s.at))
            && let Some(r) = mind.wits.rivals.iter_mut().find(|r| r.player == owner)
        {
            r.came_by = Some(saladin_sim::Tile::under(at));
        }
    }
    mind.wits.near = now;
    mind.wits.looked = tick;
}

/// Strength it believes near home and near where its plan is taking place.
fn pressure(h: &Hand, mind: &Mind) -> Fx {
    let home = points(&foes_near(h, mind, h.seat, HOME, FRESH));
    let there = mind.plan.as_ref().map_or(Fx::ZERO, |p| points(&foes_near(h, mind, p.place.centre(), fx!("30"), FRESH)));
    home + there
}

/// Whether somebody there is on his way off. He is not run after: whoever runs
/// after everyone he sees is led all over the map.
fn slips(at: V2, from: V2, going: V2, mounted: bool) -> bool {
    let way = at.sub(from);
    let far = way.len();
    far > if mounted { fx!("6") } else { fx!("2.5") } && going.x * way.x + going.y * way.y > far * fx!("0.8")
}

/// Whether an enemy company is one to be fought by somebody standing at `at`:
/// near, not on its way off, and more than a couple of men looking round.
pub fn faces(foe: V2, men: i32, going: V2, at: V2, mounted: bool) -> bool {
    let near = if men <= PATROL { fx!("5") } else { CONTACT };
    dist2(foe, at) <= near * near && !slips(foe, at, going, mounted)
}

/// How a sighting is weighed by this bot: miscounted by its skill, steadily.
pub fn weigh(h: &Hand, s: &Sighting) -> Option<Band> {
    let Seen::Company { kind, men } = s.what else { return None };
    if company_def(kind).role == Role::Hull {
        return None;
    }
    let men = misjudge(Fx::from_num(men), h.skill.blur, s.id as u32);
    Some(Band { kind, men, heart: Fx::ONE })
}

/// Enemy companies it believes within `reach` of a place, seen no longer than
/// `age` ticks ago.
pub fn foes_near(h: &Hand, mind: &Mind, at: V2, reach: Fx, age: u64) -> Vec<Band> {
    mind.sightings
        .iter()
        .filter(|s| h.tick - s.tick <= age && !s.lost && dist2(s.at, at) <= reach * reach && !h.overseas(s.at, at))
        .filter_map(|s| weigh(h, s))
        .collect()
}

/// Strength it expects a player to have that nobody has seen: what a town of
/// this age raises, less what is accounted for and what has fallen.
pub fn unseen(h: &Hand, mind: &Mind, player: u64) -> Fx {
    let grown = (Fx::from_num(h.secs()) / 120 + Fx::ONE).min(fx!("9"));
    let rival = mind.wits.rivals.iter().find(|r| r.player == player);
    let slain = rival.map_or(Fx::ZERO, |r| r.slain);
    // Whoever has just looked at his castle knows most of what he has.
    let age = rival.filter(|r| r.seen > 0).map_or(Fx::MAX, |r| Fx::from_num((h.tick - r.seen) / TICKS_PER_SECOND));
    let doubt = (fx!("0.3") + age / 400).min(Fx::ONE);
    let known: Fx = mind
        .sightings
        .iter()
        .filter(|s| s.owner == player)
        .filter_map(|s| Some(points(&[weigh(h, s)?]) * s.confidence(h.tick)))
        .sum();
    (grown - known - slain * fx!("0.7")).max(Fx::ZERO) * doubt
}

/// Whether the ground near a place has been looked at lately.
pub fn current(h: &Hand, mind: &Mind, at: V2, ticks: u64) -> bool {
    let site = mind.wits.holdings.iter().find(|s| dist(s.at.centre(), at) < 6).map(|s| s.seen);
    let seat = mind.wits.rivals.iter().find(|r| dist(r.seat.centre(), at) < 6).map(|r| r.seen);
    site.or(seat).is_some_and(|t| t > 0 && h.tick - t <= ticks)
}
