//! Everything a bot may know about itself without looking: its own people,
//! companies, buildings and stores, read once at the start of its turn.

use crate::*;
use saladin_sim::companies::Role;
use saladin_sim::map::{Domain, RegionId};
use saladin_sim::pathfinding::clear_straight_line;
use saladin_sim::planner::odds::Band;
use saladin_sim::planner::{Character, Skill, character, skill};
use saladin_sim::structures::Footing;
use saladin_sim::{
    BuildingKind, CompanyKind, Difficulty, Drill, Faction, Fx, Good, Order, Persona, Standard, Tile, Trait, V2, company_def, strength_of,
    fx,
};
use std::collections::HashSet;

/// One of its own companies.
#[derive(Clone, Debug)]
pub struct Own {
    pub id: u64,
    pub kind: CompanyKind,
    pub men: i32,
    pub size: i32,
    pub at: V2,
    /// Courage from zero to one hundred.
    pub nerve: i32,
    pub broken: bool,
    pub last_blow: u64,
    pub thirst: Fx,
    pub fed: Fx,
    pub order: Order,
    /// The building or ship it is in.
    pub host: u64,
    /// Every man of it is in there.
    pub inside: bool,
    /// So many of its men are up on a wall.
    pub aloft: i32,
    pub fresh: bool,
    pub honours: u8,
    pub trait_: Option<Trait>,
    pub standard: Standard,
    pub refilling: bool,
    /// Share of their health the men, or the timbers of a ship, still have.
    pub sound: Fx,
}

impl Own {
    pub fn band(&self) -> Band {
        let dry = (Fx::ONE - self.thirst / 200).clamp(fx!("0.5"), Fx::ONE);
        let fed = self.fed.clamp(fx!("0.5"), Fx::ONE);
        Band { kind: self.kind, men: Fx::from_num(self.men), heart: Fx::from_num(self.nerve.max(5)) / 100 * dry * fed }
    }

    /// Whole companies it counts for.
    pub fn points(&self) -> Fx {
        strength_of(self.kind, self.men)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Lord {
    pub player: u64,
    pub team: u8,
    pub fallen: bool,
}

pub struct Hand {
    pub tick: u64,
    pub player: u64,
    pub side: Faction,
    pub team: u8,
    pub persona: Persona,
    pub skill: &'static Skill,
    pub ch: &'static Character,
    pub rules: saladin_sim::Rules,
    pub stock: saladin_sim::Goods,
    pub cause: Cause,
    pub mood: i32,
    pub policy: Policy,
    pub keep: Option<(u64, Building)>,
    /// Home, wherever that is now.
    pub seat: V2,
    pub buildings: Vec<Piece>,
    /// Tiles nobody of his walks through: every standing wall and tower, and the
    /// gates of others.
    walls: HashSet<Tile>,
    pub bands: Vec<Own>,
    /// His ships that carry people, which are no part of the host.
    pub hulls: Vec<Own>,
    /// His ships that fight.
    pub fleet: Vec<Own>,
    pub map: Map,
    pub heads: i32,
    pub commander: Option<(u64, V2, Commander)>,
    /// Everybody in the match, itself included.
    pub lords: Vec<Lord>,
}

#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub id: u64,
    pub b: Building,
    pub rising: bool,
}

pub fn skill_of(world: &World, player: u64) -> &'static Skill {
    skill(temper(world, player).0)
}

/// A steward minding the realm of a player who has left is a careful one.
fn temper(world: &World, player: u64) -> (Difficulty, Persona) {
    match get::<Realm>(world, player).map(|r| r.control) {
        Some(Control::Bot { difficulty, persona }) => (difficulty, persona),
        _ => (Difficulty::Normal, Persona::Steward),
    }
}

impl Hand {
    pub fn read(world: &mut World, player: u64) -> Hand {
        let (_, persona) = temper(world, player);
        let mut lords: Vec<Lord> = world
            .query::<(&GameId, &Realm)>()
            .iter(world)
            .map(|(id, r)| Lord { player: id.0, team: r.team, fallen: r.fallen_at.is_some() })
            .collect();
        lords.sort_unstable_by_key(|l| l.player);
        let mut buildings: Vec<Piece> = world
            .query::<(&GameId, &Owner, &Building, Has<Raising>)>()
            .iter(world)
            .filter(|(_, o, ..)| o.0 == player)
            .map(|(id, _, b, rising)| Piece { id: id.0, b: *b, rising })
            .collect();
        buildings.sort_unstable_by_key(|p| p.id);
        let tick = world.resource::<Tick>().0;
        let mut ids: Vec<u64> = world
            .query_filtered::<(&GameId, &Owner), With<Company>>()
            .iter(world)
            .filter(|(_, o)| o.0 == player)
            .map(|(id, _)| id.0)
            .collect();
        ids.sort_unstable();
        let (hulls, bands): (Vec<Own>, Vec<Own>) =
            ids.into_iter().filter_map(|id| own(world, id, tick)).partition(|b| company_def(b.kind).role == Role::Hull);
        let (fleet, hulls) = hulls.into_iter().partition(|b| saladin_sim::ships::is_warship(b.kind));
        let heads =
            world.query_filtered::<&Owner, With<Settler>>().iter(world).filter(|o| o.0 == player).count() as i32;
        let commander = world
            .query::<(&GameId, &Owner, &Body, &Commander)>()
            .iter(world)
            .find(|(_, o, ..)| o.0 == player)
            .map(|(id, _, b, c)| (id.0, b.pos, *c));
        let keep = crate::commands::home_keep(world, player);
        let seat = keep
            .map(|k| k.1.centre())
            .or(buildings.iter().find(|p| p.b.def().store && p.b.standing()).map(|p| p.b.centre()))
            .or(buildings.first().map(|p| p.b.centre()))
            // He may hold nothing but the City.
            .or_else(|| crate::systems::Lay::read(world).side(player)?.seat.map(|s| s.at))
            .unwrap_or_default();
        let realm = get::<Realm>(world, player).expect("a minded realm");
        let (side, team) = (realm.faction, realm.team);
        let bars = |owner: u64, b: &Building| match b.def().footing {
            Footing::Walkway(_) | Footing::Climb(_) => b.standing(),
            Footing::Gate(_) => b.standing() && lords.iter().any(|l| l.player == owner && l.team != team),
            _ => false,
        };
        let walls = world
            .query::<(&Owner, &Building)>()
            .iter(world)
            .filter(|(o, b)| bars(o.0, b))
            .flat_map(|(_, b)| saladin_sim::placement::covered(b.kind, b.at, b.facing))
            .collect();
        Hand {
            tick,
            player,
            side,
            team,
            persona,
            skill: skill_of(world, player),
            ch: character(side, persona),
            rules: world.resource::<Match>().rules,
            stock: get::<Treasury>(world, player).map_or(saladin_sim::Goods::NONE, |t| t.0),
            cause: get::<Cause>(world, player).cloned().unwrap_or_default(),
            mood: get::<Mood>(world, player).map_or(50, |m| m.0),
            policy: get::<Policy>(world, player).copied().unwrap_or_default(),
            keep,
            seat,
            buildings,
            walls,
            bands,
            hulls,
            fleet,
            map: world.resource::<Map>().clone(),
            heads,
            commander,
            lords,
        }
    }

    /// The body of land a place belongs to; the built middle of a site counts as
    /// the land round it.
    pub fn land(&self, at: V2) -> Option<RegionId> {
        self.map.region(Domain::Land, at).or_else(|| self.map.region(Domain::Land, self.map.nearest_open(Domain::Land, at, 8)?))
    }

    /// Where the ships of his first harbour lie.
    pub fn berth(&self, map: &Map) -> Option<V2> {
        let port = self.standing(BuildingKind::Harbour).next()?;
        saladin_sim::placement::berth(map, port.b.kind, port.b.at, port.b.facing).map(Tile::centre)
    }

    /// Whether water lies between two places.
    pub fn overseas(&self, a: V2, b: V2) -> bool {
        self.land(a).zip(self.land(b)).is_some_and(|(a, b)| a != b)
    }

    /// Whether a wall lies between two places, so that nobody at one has to do
    /// with anybody at the other until it is down or gone round.
    pub fn walled(&self, a: V2, b: V2) -> bool {
        !self.walls.is_empty() && !clear_straight_line(&|x, y| !self.walls.contains(&Tile::new(x, y)), a, b)
    }

    pub fn secs(&self) -> u64 {
        self.tick / TICKS_PER_SECOND
    }

    pub fn hostile(&self, player: u64) -> bool {
        player != self.player && self.lords.iter().find(|l| l.player == player).is_none_or(|l| l.team != self.team)
    }

    pub fn allies(&self) -> impl Iterator<Item = u64> + '_ {
        self.lords.iter().filter(|l| l.team == self.team && l.player != self.player && !l.fallen).map(|l| l.player)
    }

    pub fn alive(&self, player: u64) -> bool {
        self.lords.iter().any(|l| l.player == player && !l.fallen)
    }

    pub fn band(&self, id: u64) -> Option<&Own> {
        self.bands.iter().find(|b| b.id == id)
    }

    pub fn standing(&self, kind: BuildingKind) -> impl Iterator<Item = &Piece> {
        self.buildings.iter().filter(move |p| p.b.kind == kind && p.b.standing())
    }

    /// Whether it carries off a trick of this difficulty.
    pub fn sly(&self, needs: i32) -> bool {
        i32::from(self.ch.guile) * i32::from(self.skill.craft) / 100 >= needs
    }

    pub fn has(&self, good: Good) -> i32 {
        self.stock.get(good)
    }
}

fn own(world: &World, id: u64, tick: u64) -> Option<Own> {
    let c = get::<Company>(world, id)?;
    let men = get::<Men>(world, id)?;
    let (mut sum, mut n, mut host) = (V2::ZERO, 0, 0);
    let (mut hp, mut whole, mut housed, mut aloft) = (0, 0, 0, 0);
    for e in men.iter() {
        if let Some(b) = world.get::<Body>(e) {
            sum = sum.add(b.pos);
            n += 1;
            aloft += i32::from(b.layer == saladin_sim::Layer::Walkway);
        }
        if let Some(h) = world.get::<Housed>(e) {
            (host, housed) = (h.host, housed + 1);
        }
        if let Some(h) = world.get::<Health>(e) {
            (hp, whole) = (hp + h.hp.max(0), whole + h.max);
        }
    }
    if n == 0 {
        return None;
    }
    let nerve = *get::<Nerve>(world, id)?;
    let supply = *get::<Supply>(world, id)?;
    let drill = *get::<DrillState>(world, id)?;
    Some(Own {
        id,
        kind: c.kind,
        men: n,
        size: i32::from(c.size),
        at: V2::new(sum.x / i64::from(n), sum.y / i64::from(n)),
        nerve: nerve.now.to_num::<i32>().clamp(0, 100),
        broken: nerve.broken,
        last_blow: nerve.last_blow,
        thirst: supply.thirst,
        fed: supply.fed,
        order: get::<Orders>(world, id)?.now,
        host,
        inside: housed == n,
        aloft,
        fresh: tick >= drill.ready_at && drill.drill == Drill::None,
        honours: c.honours,
        trait_: c.trait_,
        standard: c.standard,
        refilling: c.refilling,
        sound: Fx::from_num(hp) / i64::from(whole.max(1)),
    })
}

impl Hand {
    /// Whether two others would fight each other rather than side by side.
    pub fn hostile_to_each_other(&self, a: u64, b: u64) -> bool {
        let team = |p: u64| self.lords.iter().find(|l| l.player == p).map(|l| l.team);
        a != b && (team(a).is_none() || team(a) != team(b))
    }
}
