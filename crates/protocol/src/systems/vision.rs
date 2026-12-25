//! What each team sees, spots and remembers. Everything a bot or a client's fog
//! may use comes from `Vision` or from `known`, and neither says more.

use crate::*;
use bevy_ecs::system::SystemParam;
use bevy_platform::collections::HashMap;
use saladin_sim::fortress::height;
use saladin_sim::water::aridity;
use saladin_sim::sight::{COVER_SPOT, Lie, Memory, SIGHT_CELL, SIGHT_SIDE, covers};
use saladin_sim::{BuildState, BuildingKind, Call, CompanyKind, Fx, Layer, SiteKind, Tile, company_def, dist2, fx, hostile};

const LEADER_SIGHT: Fx = fx!("14");
const FORD_SIGHT: Fx = fx!("20");
const SETTLER_SIGHT: Fx = fx!("6");
/// Desert guides show this much round what an enemy would rather hide.
const GUIDED: Fx = fx!("4");

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(look.in_set(SimSet::Know));
}

#[derive(Clone, Copy)]
struct Eye {
    team: u8,
    cell: i32,
    /// Reach at the height it looks from, for telling the better of two.
    radius: Fx,
    storeys: u8,
    at: V2,
}

/// Kept between looks so that looking allocates nothing.
#[derive(Default)]
struct Scratch {
    lie: Option<Lie>,
    eyes: Vec<Eye>,
    wary: HashMap<u64, bool>,
    seen: Vec<(u8, u64)>,
    buildings: Vec<(u8, Memory, bool)>,
    memory: Vec<Memory>,
}

type Afoot = (Without<Soldier>, Without<Housed>);
type Piece = (
    &'static GameId,
    &'static Owner,
    &'static Building,
    &'static Health,
    Option<&'static Gate>,
    Has<Burning>,
);

/// Everybody and everything there is to look at, and to look from.
#[derive(SystemParam)]
struct Scene<'w, 's> {
    rules: Res<'w, Match>,
    tick: Res<'w, Tick>,
    map: Res<'w, Map>,
    works: Res<'w, Works>,
    realms: Query<'w, 's, (&'static GameId, &'static Realm, &'static Cause)>,
    caravans: Query<'w, 's, (&'static Owner, &'static Body), With<Caravan>>,
    companies: Query<'w, 's, (&'static GameId, &'static Route, &'static Nerve), With<Company>>,
    men: Query<'w, 's, (&'static Owner, &'static Body, &'static Soldier, &'static Member), Without<Housed>>,
    others:
        Query<'w, 's, (&'static GameId, &'static Owner, &'static Body, Option<&'static Commander>), Afoot>,
    buildings: Query<'w, 's, Piece>,
    sites: Query<'w, 's, (&'static Owner, &'static Site)>,
}

fn look(scene: Scene, mut vision: ResMut<Vision>, mut scratch: Local<Scratch>) {
    let Scene { rules, tick, map, works, realms, caravans, companies, men, others, buildings, sites } = scene;
    let fog = rules.rules.has(Rules::FOG);
    let teams: HashMap<u64, u8> = realms.iter().map(|(id, r, _)| (id.0, r.team)).collect();
    let team_of = |o: &Owner| teams.get(&o.0).copied();
    let s = &mut *scratch;
    if s.lie.is_none() || map.is_changed() {
        s.lie = Some(Lie::of(&map));
    }
    let lie = s.lie.as_ref().expect("just laid");

    s.eyes.clear();
    let mut open_eye = |o: &Owner, at: V2, radius: Fx, storeys: u8| {
        if let Some(team) = team_of(o) {
            let t = Tile::under(at);
            let cell = t.ty.div_euclid(SIGHT_CELL) * SIGHT_SIDE + t.tx.div_euclid(SIGHT_CELL);
            s.eyes.push(Eye { team, cell, radius, storeys, at });
        }
    };
    let storeys = |b: &Body| match b.layer {
        Layer::Ground => 0,
        Layer::Walkway => works.vantage(Tile::under(b.pos), b.layer).height,
    };
    for (o, b, m, _) in &men {
        open_eye(o, b.pos, company_def(m.kind).sight, storeys(b));
    }
    for (_, o, b, leads) in &others {
        open_eye(o, b.pos, if leads.is_some() { LEADER_SIGHT } else { SETTLER_SIGHT }, storeys(b));
    }
    for (_, o, b, ..) in buildings.iter().filter(|(_, _, b, ..)| b.standing() && b.def().sight > 0) {
        open_eye(
            o,
            b.centre(),
            b.def().sight,
            height(b.kind, b.level).max(u8::from(b.kind == BuildingKind::Keep) * 3),
        );
    }
    for (o, site) in &sites {
        // Where water is no prize, a well is a post that watches the crossing.
        let ford = site.kind == SiteKind::Well && aridity(map.tile(site.at).cover) == 0;
        open_eye(o, site.at.centre(), if ford { FORD_SIGHT } else { LEADER_SIGHT }, 1);
    }
    for (_, guided, _) in realms.iter().filter(|(_, r, c)| r.fallen_at.is_none() && c.under(Call::Guides, tick.0)) {
        let lords = others.iter().filter(|o| o.3.is_some()).map(|(_, o, b, _)| (o, b.pos));
        let camps = buildings.iter().filter(|(_, _, b, ..)| b.kind == BuildingKind::Camp && b.standing()).map(|(_, o, b, ..)| (o, b.centre()));
        for (o, at) in caravans.iter().map(|(o, b)| (o, b.pos)).chain(lords).chain(camps) {
            if team_of(o).is_some_and(|theirs| hostile(theirs, guided.team)) {
                let t = Tile::under(at);
                let cell = t.ty.div_euclid(SIGHT_CELL) * SIGHT_SIDE + t.tx.div_euclid(SIGHT_CELL);
                s.eyes.push(Eye { team: guided.team, cell, radius: GUIDED, storeys: 0, at });
            }
        }
    }
    // One pair of eyes in a cell is as good as twelve.
    s.eyes
        .sort_unstable_by_key(|e| (e.team, e.cell, std::cmp::Reverse((e.radius, e.storeys)), e.at.x, e.at.y));
    for sight in &mut vision.0 {
        if fog { sight.close_eyes() } else { sight.see_all() }
    }
    let mut last = None;
    for e in &s.eyes {
        if fog && last.replace((e.team, e.cell)) != Some((e.team, e.cell)) {
            vision.0[usize::from(e.team)].look(lie, e.at, e.radius, e.storeys);
        }
    }

    let near = |team: u8, p: V2, reach: Fx| {
        let from = s.eyes.partition_point(|e| e.team < team);
        s.eyes[from..].iter().take_while(|e| e.team == team).any(|e| dist2(e.at, p) <= reach * reach)
    };
    // Only a company that stands still and has kept quiet can lie in wait.
    s.wary.clear();
    s.wary.extend(companies.iter().map(|(id, r, n)| {
        // Whoever fights has given himself away.
        let quiet = !n.under_blows(tick.0);
        (id.0, r.arrived && quiet)
    }));
    s.seen.clear();
    let count = vision.0.len() as u8;
    for (o, b, _, m) in &men {
        let own = team_of(o);
        let hidden = b.layer == Layer::Ground
            && covers(map.tile(Tile::under(b.pos)).cover)
            && s.wary.get(&m.0).copied().unwrap_or(false);
        for team in (0..count).filter(|&t| Some(t) != own) {
            let sight = &vision.0[usize::from(team)];
            if !fog || (sight.sees(b.pos) && (!hidden || near(team, b.pos, COVER_SPOT))) {
                s.seen.push((team, m.0));
            }
        }
    }
    s.seen.sort_unstable();
    s.seen.dedup();
    let marched = s.seen.len();
    for (id, o, b, leads) in &others {
        let own = team_of(o);
        for team in (0..count).filter(|&t| Some(t) != own) {
            let with = leads.map_or(0, |c| c.with);
            let seen = if with != 0 {
                s.seen[..marched].binary_search(&(team, with)).is_ok()
            } else {
                vision.0[usize::from(team)].sees(b.pos)
            };
            if seen {
                s.seen.push((team, id.0));
            }
        }
    }
    s.seen.sort_unstable();

    s.buildings.clear();
    for (id, o, b, h, gate, burning) in &buildings {
        if b.state == BuildState::Blueprint {
            continue;
        }
        let trap = !burning && matches!(b.kind, BuildingKind::PitchTrench | BuildingKind::Postern)
            || b.kind == BuildingKind::Stakes && covers(map.tile(b.at).cover);
        let row = Memory {
            id: id.0,
            owner: o.0,
            kind: b.kind,
            at: b.at,
            facing: b.facing,
            level: b.level,
            state: b.state,
            hp: h.hp,
            open: gate.is_some_and(|g| g.open),
        };
        s.buildings.push((team_of(o).unwrap_or(works::NEUTRAL), row, trap));
    }
    s.buildings.sort_unstable_by_key(|b| b.1.id);

    for team in 0..count {
        let sight = &mut vision.0[usize::from(team)];
        let from = s.seen.partition_point(|e| e.0 < team);
        sight.spotted.clear();
        sight.spotted.extend(s.seen[from..].iter().take_while(|e| e.0 == team).map(|e| e.1));

        // Old memories and today's ground, side by side in order of id.
        s.memory.clear();
        let mut old = sight.memory.iter().copied().peekable();
        for &(whose, now, trap) in &s.buildings {
            // What stood here and is gone is remembered until somebody looks.
            while let Some(gone) = old.next_if(|m| m.id < now.id) {
                if !sees_any(sight, &gone) {
                    s.memory.push(gone);
                }
            }
            let before = old.next_if(|m| m.id == now.id);
            if whose == team {
                continue;
            }
            let found = before.is_some() || !trap || near(team, now.at.centre(), COVER_SPOT);
            if sees_any(sight, &now) && found {
                s.memory.push(now);
            } else {
                s.memory.extend(before);
            }
        }
        for gone in old {
            if !sees_any(sight, &gone) {
                s.memory.push(gone);
            }
        }
        if sight.memory != s.memory {
            std::mem::swap(&mut sight.memory, &mut s.memory);
        }
    }
}

fn sees_any(sight: &saladin_sim::sight::Sight, m: &Memory) -> bool {
    saladin_sim::placement::covered(m.kind, m.at, m.facing).any(|t| sight.sees(t.centre()))
}

/// A company as others make it out: what it is, how many and how they bear
/// themselves, never its orders or its supplies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Banner {
    pub id: u64,
    pub owner: u64,
    pub kind: CompanyKind,
    /// Men in view, and the middle of them.
    pub men: u8,
    pub at: V2,
    /// Its nerve to the nearest ten, as anybody can tell who looks at the ranks.
    pub nerve: u8,
    pub broken: bool,
    /// Under blows or arrows a moment ago.
    pub fighting: bool,
}

/// Everything a team may know about everybody else.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub companies: Vec<Banner>,
    /// Commanders, settlers and caravans: id, owner and place.
    pub people: Vec<(u64, u64, V2)>,
    pub buildings: Vec<Memory>,
}

/// What `team` knows of the others at this moment. A bot's belief and the client's
/// fog are fed from here. Whoever has stepped out of sight since the last look is
/// left out, so a place is never told for ground that is dark.
pub fn known(world: &World, team: u8) -> Known {
    let Some(sight) = world.resource::<Vision>().0.get(usize::from(team)) else { return Known::default() };
    let mut out = Known { buildings: sight.memory.clone(), ..Known::default() };
    for &id in &sight.spotted {
        let owner = get::<Owner>(world, id).map_or(0, |o| o.0);
        if let Some(c) = get::<Company>(world, id) {
            let men: Vec<V2> = commands::men_of(world, id)
                .into_iter()
                .filter(|(_, e)| world.get::<Housed>(*e).is_none())
                .filter_map(|(_, e)| world.get::<Body>(e))
                .map(|b| b.pos)
                .filter(|&p| sight.sees(p))
                .collect();
            if !men.is_empty() {
                let n = Fx::from_num(men.len() as i32);
                let sum = men.iter().fold(V2::ZERO, |a, p| a.add(*p));
                let at = V2::new(sum.x / n, sum.y / n);
                let nerve = get::<Nerve>(world, id).copied().unwrap_or_default();
                out.companies.push(Banner {
                    id,
                    owner,
                    kind: c.kind,
                    men: men.len() as u8,
                    at,
                    nerve: (nerve.now / 10).round().to_num::<u8>() * 10,
                    broken: nerve.broken,
                    fighting: nerve.under_blows(world.resource::<Tick>().0),
                });
            }
        } else if let Some(b) = get::<Body>(world, id).filter(|b| sight.sees(b.pos)) {
            out.people.push((id, owner, b.pos));
        }
    }
    out
}
