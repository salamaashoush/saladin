use crate::*;
use saladin_sim::cause::*;
use saladin_sim::{
    Boon, BuildingKind, CompanyKind, Domain, Faction, Fx, Good, Role, SiteKind, dist2, strength_of,
};

/// A place just taken pays nothing for this long.
const SETTLING: u64 = 20 * TICKS_PER_SECOND;
/// Less than this share of the strongest force present cannot hold up a claim.
const TOKEN: Fx = saladin_sim::fx!("0.3");
/// Seconds of quiet before men recover.
const QUIET: u64 = 5 * TICKS_PER_SECOND;

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems((super::sea::blockade, hold).chain().in_set(SimSet::Campaign));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seated {
    /// The Keep, City or Camp the realm is ruled from.
    pub id: u64,
    pub at: V2,
}

#[derive(Clone, Copy, Debug)]
pub struct Side {
    pub id: u64,
    pub team: u8,
    pub faction: Faction,
    pub colour: u8,
    pub fallen: bool,
    pub seat: Option<Seated>,
}

/// One company as the campaign counts it.
#[derive(Clone, Copy, Debug)]
pub struct Band {
    pub id: u64,
    pub owner: u64,
    pub team: u8,
    pub kind: CompanyKind,
    pub at: V2,
    pub men: i32,
    pub strength: Fx,
    pub broken: bool,
    pub halted: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Post {
    pub id: u64,
    pub owner: u64,
    pub kind: BuildingKind,
    pub at: V2,
}

/// The map as a campaign sees it: who sits where, who holds what, who is near.
/// Every list is in id order.
pub struct Lay {
    pub tick: u64,
    pub sides: Vec<Side>,
    pub bands: Vec<Band>,
    /// Standing stores and markets.
    pub posts: Vec<Post>,
    pub sites: Vec<(u64, u64, Site)>,
}

impl Lay {
    pub fn read(world: &World) -> Lay {
        let mut sides: Vec<Side> = Vec::new();
        if let Some(mut q) = world.try_query::<(&GameId, &Realm)>() {
            sides.extend(q.iter(world).map(|(id, r)| Side {
                id: id.0,
                team: r.team,
                faction: r.faction,
                colour: r.colour,
                fallen: r.fallen_at.is_some(),
                seat: None,
            }));
        }
        sides.sort_unstable_by_key(|s| s.id);
        let team = |player: u64| sides.iter().find(|s| s.id == player).map_or(works::NEUTRAL, |s| s.team);

        let mut bands = Vec::new();
        if let Some(mut q) = world.try_query::<(&GameId, &Owner, &Company, &Route, &Nerve, &Men)>() {
            bands.extend(q.iter(world).map(|(id, o, c, r, n, men)| {
                let men = men.iter().count() as i32;
                Band {
                    id: id.0,
                    owner: o.0,
                    team: team(o.0),
                    kind: c.kind,
                    at: r.anchor,
                    men,
                    strength: strength_of(c.kind, men),
                    broken: n.broken,
                    halted: r.arrived,
                }
            }));
        }
        bands.sort_unstable_by_key(|b| b.id);

        let mut posts = Vec::new();
        if let Some(mut q) = world.try_query::<(&GameId, &Owner, &Building)>() {
            posts.extend(
                q.iter(world)
                    .filter(|(_, _, b)| b.standing() && (b.def().store || b.kind == BuildingKind::Market))
                    .map(|(id, o, b)| Post { id: id.0, owner: o.0, kind: b.kind, at: b.centre() }),
            );
        }
        posts.sort_unstable_by_key(|p| p.id);

        let mut sites = Vec::new();
        if let Some(mut q) = world.try_query::<(&GameId, &Owner, &Site)>() {
            sites.extend(q.iter(world).map(|(id, o, s)| (id.0, o.0, *s)));
        }
        sites.sort_unstable_by_key(|s| s.0);

        let map = world.get_resource::<Map>();
        for s in &mut sides {
            let first = map.and_then(|m| m.seats().get(usize::from(s.colour))).map(|s| s.keep.centre());
            let keep = posts
                .iter()
                .filter(|p| p.owner == s.id && p.kind == BuildingKind::Keep)
                .min_by_key(|p| (first.map_or(Fx::ZERO, |f| dist2(f, p.at)), p.id));
            let city = sites.iter().find(|(_, o, c)| *o == s.id && c.kind == SiteKind::City);
            let camp = posts.iter().find(|p| p.owner == s.id && p.kind == BuildingKind::Camp);
            s.seat = keep
                .map(|p| Seated { id: p.id, at: p.at })
                .or_else(|| city.map(|(id, _, c)| Seated { id: *id, at: c.at.centre() }))
                .or_else(|| camp.map(|p| Seated { id: p.id, at: p.at }));
        }
        let tick = world.resource::<Tick>().0;
        Lay { tick, sides, bands, posts, sites }
    }

    pub fn side(&self, player: u64) -> Option<&Side> {
        self.sides.iter().find(|s| s.id == player)
    }

    pub fn team(&self, player: u64) -> u8 {
        self.side(player).map_or(works::NEUTRAL, |s| s.team)
    }

    /// Steady companies on land within `reach` of a place.
    pub fn near(&self, at: V2, reach: Fx) -> impl Iterator<Item = &Band> {
        self.bands.iter().filter(move |b| {
            !b.broken && b.strength > Fx::ZERO && dist2(b.at, at) <= reach * reach
        })
    }

    pub fn strength_near(&self, team: u8, at: V2, reach: Fx) -> Fx {
        self.near(at, reach).filter(|b| b.team == team).map(|b| b.strength).sum()
    }

    pub fn city(&self) -> Option<&(u64, u64, Site)> {
        self.sites.iter().find(|s| s.2.kind == SiteKind::City)
    }

    /// Who stands on a site.
    pub fn grip(&self, holder: u64, site: &Site) -> Grip {
        let at = site.at.centre();
        let mut there: Vec<(u8, Fx)> = Vec::new();
        for b in self.near(at, site_reach(site.kind)) {
            match there.iter_mut().find(|t| t.0 == b.team) {
                Some(t) => t.1 += b.strength,
                None => there.push((b.team, b.strength)),
            }
        }
        let strongest = there.iter().map(|t| t.1).max().unwrap_or(Fx::ZERO);
        // Militia keeps the City from raiders and opens the gate to a host.
        let militia = holder == 0 && site.kind == SiteKind::City;
        there.retain(|&(team, s)| {
            if team == works::NEUTRAL { militia && strongest < CITY_YIELDS } else { s >= strongest * TOKEN }
        });
        let home = if holder == 0 { works::NEUTRAL } else { self.team(holder) };
        let foes: Vec<(u8, Fx)> = there.iter().copied().filter(|t| t.0 != home).collect();
        match foes[..] {
            [] => Grip::Quiet,
            [(team, s)] if there.len() == 1 && s >= claim_least(site.kind) => {
                let at = site.at.centre();
                // The realm that brought most men is given the place.
                let by = self
                    .sides
                    .iter()
                    .filter(|s| s.team == team && !s.fallen)
                    .map(|p| (self.near(at, site_reach(site.kind)).filter(|b| b.owner == p.id).map(|b| b.strength).sum::<Fx>(), p.id))
                    .max_by_key(|&(s, id)| (s, std::cmp::Reverse(id)));
                by.map_or(Grip::Quiet, |(_, id)| Grip::Taking(id))
            }
            [_] if there.len() == 1 => Grip::Quiet,
            _ => Grip::Contested(foes[0].0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// Nobody hostile to its holder is strong enough to count.
    Quiet,
    /// This player's side stands there alone.
    Taking(u64),
    /// Two sides stand there; nothing moves.
    Contested(u8),
}

pub(super) fn hold(world: &mut World) {
    if !world.resource::<Match>().rules.has(Rules::CAMPAIGN) {
        return;
    }
    if world.resource::<Tick>().0 == 0 {
        garrison_city(world);
    }
    let mut lay = Lay::read(world);
    let mut taken = false;
    for i in 0..lay.sites.len() {
        taken |= claim(world, &lay, i);
    }
    if taken {
        lay = Lay::read(world);
    }
    link(world, &mut lay);
    tend(world, &lay);
}

/// Three companies of townsmen, so that nobody walks into an empty City.
fn garrison_city(world: &mut World) {
    let lay = Lay::read(world);
    let Some((_, 0, city)) = lay.city().copied() else { return };
    let at = city.at.centre();
    for n in 0..CITY_MILITIA {
        let heading = (n * 5) as u8;
        let post = at.add(saladin_sim::formation::heading_dir(heading).scale(saladin_sim::fx!("10")));
        setup::raise_company(world, 0, CompanyKind::Levy, 16, post, heading);
    }
}

/// One second of standing on a site. True when it changed hands.
fn claim(world: &mut World, lay: &Lay, i: usize) -> bool {
    let (id, holder, site) = lay.sites[i];
    let mut s = site;
    let mut threat = None;
    match lay.grip(holder, &site) {
        Grip::Quiet => {
            s.claim = (s.claim - claim_step(false) * 2).max(Fx::ZERO);
            if s.claim == Fx::ZERO {
                s.claimant = 0;
            }
        }
        Grip::Contested(team) => {
            if s.claimant == 0
                && let Some(by) = lay.sides.iter().find(|x| x.team == team && !x.fallen)
            {
                s.claimant = by.id;
                threat = Some(by.id);
            }
        }
        Grip::Taking(by) => {
            if s.claimant == 0 {
                threat = Some(by);
            } else if lay.team(s.claimant) != lay.team(by) {
                s.claim = Fx::ZERO;
            }
            s.claimant = by;
            s.claim += claim_step(holder != 0);
            if holder == 0 && s.kind == SiteKind::City {
                // Townsmen who open the gate to a host go home.
                let near = site_reach(SiteKind::City);
                for b in lay.bands.iter().filter(|b| b.owner == 0 && dist2(b.at, s.at.centre()) <= near * near) {
                    disband(world, b.id);
                }
            }
        }
    }
    let by = s.claimant;
    let taken = s.claim >= Fx::ONE;
    let Some(e) = entity(world, id) else { return false };
    if s != site {
        *world.get_mut::<Site>(e).expect("listed as a site") = s;
    }
    if taken {
        pass_to(world, e, by);
    } else if let Some(by) = threat.filter(|_| holder != 0 || s.kind == SiteKind::City) {
        world.resource_mut::<Chronicle>().0.push(Event::SiteThreatened { site: id, by });
    }
    taken
}

/// Give a site a new holder, who has yet to settle it.
pub(super) fn pass_to(world: &mut World, e: Entity, by: u64) {
    let tick = world.resource::<Tick>().0;
    let Some(&GameId(site)) = world.get::<GameId>(e) else { return };
    let Some(mut s) = world.get_mut::<Site>(e) else { return };
    let settling = if s.kind == SiteKind::City { CITY_HAIL } else { SETTLING };
    *s = Site {
        claimant: 0,
        claim: Fx::ZERO,
        grant: Grant::default(),
        settled_at: tick + settling,
        linked: false,
        ..*s
    };
    world.entity_mut(e).insert(Owner(by));
    world.resource_mut::<Chronicle>().0.push(Event::SiteTaken { site, by });
}

/// Take a company and everyone aboard it off the field.
pub(super) fn disband(world: &mut World, company: u64) {
    let mut housed = world.query::<(&GameId, &Housed)>();
    let aboard: Vec<u64> = housed.iter(world).filter(|(_, h)| h.host == company).map(|(id, _)| id.0).collect();
    for (id, _) in commands::men_of(world, company) {
        despawn(world, id);
    }
    despawn(world, company);
    let ranks: Vec<u64> = aboard.iter().filter_map(|&id| get::<Member>(world, id)).map(|m| m.0).collect();
    aboard.into_iter().for_each(|id| despawn(world, id));
    for id in ranks {
        close_ranks(world, id);
    }
}

/// Dress a company that lost men outside a fight, or end it if none are left.
pub(super) fn close_ranks(world: &mut World, company: u64) {
    if commands::men_of(world, company).is_empty() {
        despawn(world, company);
    } else {
        commands::dress(world, company);
    }
}

/// Walk each realm's chain of places outward from its seat.
fn link(world: &mut World, lay: &mut Lay) {
    let map = world.resource::<Map>().clone();
    let mut linked = vec![false; lay.sites.len()];
    for side in lay.sides.iter().filter(|s| !s.fallen) {
        let Some(seat) = side.seat else { continue };
        // A harbour joins whatever its realm holds that no road leads to,
        // however far over the water.
        let mut nodes: Vec<(V2, bool, Option<usize>)> = lay
            .posts
            .iter()
            .filter(|p| p.owner == side.id && p.kind != BuildingKind::Market)
            .map(|p| (p.at, p.kind == BuildingKind::Harbour && get::<Blockaded>(world, p.id).is_none(), None))
            .collect();
        nodes.extend(
            lay.sites.iter().enumerate().filter(|(_, s)| s.1 == side.id).map(|(i, s)| (s.2.at.centre(), false, Some(i))),
        );
        let mut front = vec![(seat.at, false)];
        while let Some((from, port)) = front.pop() {
            let mut i = 0;
            while i < nodes.len() {
                let (at, harbour, site) = nodes[i];
                let joined = if map.connected(Domain::Land, from, at) {
                    dist2(from, at) <= LINK_REACH * LINK_REACH
                } else {
                    port || harbour
                };
                if joined {
                    if let Some(site) = site {
                        linked[site] = true;
                    }
                    front.push((at, harbour));
                    nodes.swap_remove(i);
                } else {
                    i += 1;
                }
            }
        }
    }
    for (s, on) in lay.sites.iter_mut().zip(linked) {
        if s.2.linked != on {
            s.2.linked = on;
            if let Some(mut site) = get_mut::<Site>(world, s.0) {
                site.linked = on;
            }
        }
    }
}

/// What villages give their lords, a second at a time.
fn tend(world: &mut World, lay: &Lay) {
    let second = lay.tick / TICKS_PER_SECOND;
    for &(id, owner, site) in lay.sites.iter().filter(|s| s.1 != 0 && s.2.linked && s.2.kind == SiteKind::Village) {
        let Some(e) = entity(world, owner) else { continue };
        let has = |b| world.get::<Council>(e).zip(world.get::<Realm>(e)).is_some_and(|(c, r)| c.has(r.faction, b));
        let (diwan, pilgrims) = (has(Boon::Diwan), has(Boon::PilgrimRoad));
        if diwan && site.settled_at > lay.tick {
            get_mut::<Site>(world, id).expect("listed as a site").settled_at = lay.tick;
        }
        if (!diwan && lay.tick < site.settled_at) || site.claimant != 0 {
            continue;
        }
        // Under a diwan the land pays its lord and its chief grant alike.
        if (site.grant == Grant::Demesne || diwan)
            && let Some(mut t) = world.get_mut::<Treasury>(e)
        {
            t.0.add(Good::Food, 1);
            t.0.add(Good::Gold, i32::from(second.is_multiple_of(4)));
        }
        if site.grant == Grant::Endowment {
            if pilgrims
                && second.is_multiple_of(3)
                && let Some(mut t) = world.get_mut::<Treasury>(e)
            {
                t.0.add(Good::Gold, 1);
            }
            for b in lay.near(site.at.centre(), site_reach(site.kind)).filter(|b| b.owner == owner && b.halted) {
                rest(world, b, lay.tick);
            }
        }
    }
}

/// A second of a hospital's care, on top of the rest men get anywhere.
fn rest(world: &mut World, band: &Band, tick: u64) {
    if company_role(band.kind) == Role::Engine {
        return;
    }
    let quiet = get::<Nerve>(world, band.id).is_some_and(|n| tick >= n.last_blow + QUIET);
    if !quiet {
        return;
    }
    if let Some(mut n) = get_mut::<Nerve>(world, band.id)
        && n.now < saladin_sim::nerve::NERVE_MAX
    {
        n.now = (n.now + Fx::from_num(2)).min(saladin_sim::nerve::NERVE_MAX);
    }
    for (_, man) in commands::men_of(world, band.id) {
        if let Some(mut h) = world.get_mut::<Health>(man)
            && h.hp < h.max
        {
            h.hp = (h.hp + (h.max / 40).max(1)).min(h.max);
        }
    }
}

fn company_role(kind: CompanyKind) -> Role {
    saladin_sim::company_def(kind).role
}
