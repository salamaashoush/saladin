//! What to build next and where. A town has a high street that is never built on,
//! trades next to those they live off, stores at the work, and its homes inside
//! the line of the wall.

use crate::KEEP_FOOTPRINT;
use super::castle::{Piece, RAYS, Steps};
use super::character::Character;
use super::ground::Ground;
use crate::companies::{Role, company_def};
use crate::enums::{Faction, Persona};
use crate::farming::watered;
use crate::fishing;
use crate::fortress::STAIR_FOOT;
use crate::goods::{Good, Goods};
use crate::labour::CALLINGS;
use crate::map::{Domain, GameMap, NodeKind, Tile};
use crate::math::{Fx, V2, dist, dist2};
use crate::placement::{self, Site};
use crate::prospect::Effect;
use crate::structures::{BuildingKind, Need, structure_def};

pub const KINDS: usize = BuildingKind::ALL.len();
/// How far the high street runs from the Keep both ways.
const STREET: i32 = 30;
/// Tiles from the Keep it looks for a lot.
const LOOK: i32 = 27;
/// The same for what needs open land and may lie before the walls.
const AFIELD: i32 = 46;

const MOST_STORES: i32 = 8;
const MOST_FISHERIES: i32 = 3;

/// Tiles between two lots worth weighing against each other.
const APART: i32 = 5;

/// What the place itself does for a building, in tiles of walking saved.
pub fn favour(effects: &[Effect]) -> i32 {
    effects
        .iter()
        .map(|e| match *e {
            Effect::Harvest { pct, .. } => (pct - 100) / 8,
            Effect::Watered => 5,
            Effect::Waters(n) => n * 4,
            Effect::Wind(pct) | Effect::Yard(pct) => pct / 3,
            Effect::Carry { tiles, .. } => -tiles / 2,
            Effect::Deposits { count, pct, .. } => count.min(6) + pct / 10,
            Effect::Schools { food, .. } => food / 4,
            Effect::Serves(n) => n * 5,
            Effect::Fouls(n) => n * -4,
            Effect::Served(_) => 4,
            Effect::Fouled(_) => -8,
            Effect::Unserved(_) => 0,
            Effect::Tinder(n) => -n.min(3),
        })
        .sum()
}

/// How a town stands when the steward looks at it.
#[derive(Clone, Copy, Debug)]
pub struct State {
    pub side: Faction,
    pub persona: Persona,
    /// Standing, rising and planned.
    pub have: [u8; KINDS],
    pub standing: [u8; KINDS],
    pub heads: i32,
    /// Companies that eat from the same stores.
    pub led: i32,
    pub beds: i32,
    pub keep_level: u8,
    /// Deposits it can reach.
    pub stone: bool,
    pub iron: bool,
    /// Arms in store, and iron to make more of.
    pub arms: i32,
    /// Everything in store that can be eaten.
    pub bread: i32,
    /// Milled and waiting for an oven.
    pub flour: i32,
    pub pitch: bool,
    pub herds: i32,
    pub fish: i32,
    /// A river or a lake runs by the town.
    pub stream: bool,
    /// The woods by its stores are nearly felled, and others stand within a walk.
    pub felled: bool,
    /// Stores are nearly full.
    pub crammed: bool,
    /// Hands with nothing to do.
    pub idle: i32,
    pub secs: u64,
    /// The City can only be reached by ship, or if not that, no rival can.
    pub isle: bool,
    pub strait: bool,
    /// How much of the finer side of a town its lord knows.
    pub arts: u8,
}

use BuildingKind::*;

/// What every town needs before it can call itself one, then what this lord
/// cares about, each as the number he wants to have by then.
fn milestones(persona: Persona) -> &'static [(BuildingKind, u8)] {
    match persona {
        Persona::Steward => &[
            (Farm, 1), (House, 1), (Store, 1), (Farm, 2), (Barracks, 1), (House, 3), (Mill, 1), (Bakery, 1), (Farm, 3),
            (Market, 1), (Store, 2), (House, 5), (Shrine, 1), (Smithy, 1), (Farm, 4), (Stable, 1), (House, 7), (Workshop, 1),
            (Farm, 5), (Store, 3), (Mill, 2), (Bakery, 2),
        ],
        Persona::Besieger => &[
            (Farm, 1), (House, 1), (Store, 1), (Barracks, 1), (Farm, 2), (House, 3), (Mill, 1), (Bakery, 1), (Smithy, 1),
            (Farm, 3), (Market, 1), (Store, 2), (House, 5), (Workshop, 1), (Stable, 1), (Shrine, 1), (Barracks, 2), (Farm, 4),
            (House, 7), (Store, 3),
        ],
        Persona::Raider => &[
            (Farm, 1), (House, 1), (Barracks, 1), (Store, 1), (Farm, 2), (House, 2), (Stable, 1), (Mill, 1), (Bakery, 1),
            (House, 4), (Farm, 3), (Market, 1), (Smithy, 1), (Store, 2), (House, 6), (Workshop, 1), (Stable, 2), (Shrine, 1),
            (Farm, 4),
        ],
        Persona::Zealot => &[
            (Farm, 1), (Barracks, 1), (House, 1), (Store, 1), (Farm, 2), (House, 2), (Shrine, 1), (Mill, 1), (Bakery, 1),
            (House, 4), (Smithy, 1), (Farm, 3), (Stable, 1), (Barracks, 2), (Store, 2), (House, 6), (Workshop, 1), (Market, 1),
            (Farm, 4),
        ],
    }
}

/// The yard where this side can raise men who need nothing from a smith.
pub fn plain_yard(side: Faction) -> Option<BuildingKind> {
    let plain = |k: &BuildingKind| {
        structure_def(*k).raises.iter().map(|&c| company_def(c)).any(|c| {
            c.side == Some(side) && matches!(c.role, Role::Foot | Role::Missile | Role::Horse) && c.price.get(Good::Arms) == 0
        })
    };
    [Barracks, Stable].into_iter().find(plain)
}

/// Buildings wanted now, the most pressing first. A few only: what cannot be
/// placed or paid yet lets the next one go ahead when it is no rival for it.
pub fn wants(s: &State) -> Vec<BuildingKind> {
    let mut out: Vec<BuildingKind> = Vec::with_capacity(4);
    let mut ask = |k: BuildingKind| {
        let ready = structure_def(k).requires.is_none_or(|r| s.standing[r as usize] > 0);
        if ready && out.len() < 4 && !out.contains(&k) {
            out.push(k);
        }
    };
    let have = |k: BuildingKind| i32::from(s.have[k as usize]);
    // While a house is raised people go on arriving, which helps nobody where a
    // third of them stand about as it is.
    if have(Farm) > 0 && s.beds - s.heads <= 2 + s.heads / 6 && s.heads < 100 && s.idle * 3 < s.heads.max(12) {
        ask(House);
    }
    // Soldiers are paid in bread first of all.
    if s.bread < 60 + s.heads * 4 && have(Farm) <= s.heads / 8 && have(Farm) > 0 {
        ask(Farm);
    }
    // Boats feed a town at once, with no mill and no oven to wait for.
    if have(Farm) > 0 && have(House) > 0 && s.fish > 1 && have(Fishery) < (s.fish / 2).min(1 + s.heads / 24).min(MOST_FISHERIES) {
        ask(Fishery);
    }
    if s.crammed && have(Store) < 5 || s.felled && have(Store) < MOST_STORES {
        ask(Store);
    }
    // Stone that cannot be cut has to be bought.
    if !s.stone && have(Market) == 0 && have(Farm) > 1 {
        ask(if have(Store) == 0 { Store } else { Market });
    }
    // Few can be led, so whoever knows his trade arms them well from the start.
    if s.arts > 1 && s.iron && have(Smithy) == 0 && have(Farm) > 1 && have(House) > 1 && s.led > 1 {
        ask(Smithy);
    }
    // A barracks without arms is an empty hall.
    if have(Barracks) > 0 && s.arms < 24 && have(Farm) > 1
        && let Some(yard) = plain_yard(s.side).filter(|&y| have(y) == 0)
    {
        ask(yard);
    }
    if have(Harbour) == 0 && (s.isle && s.secs > 180 || s.strait && s.led > 3) && have(House) > 1 && have(Farm) > 1 && have(Barracks) > 0 {
        ask(Harbour);
    }
    if s.arts > 0 && have(House) > 2 && have(Well) < have(House) / 4 + 1 {
        ask(Well);
    }
    for &(k, n) in milestones(s.persona) {
        let pointless = k == Smithy && !s.iron && s.secs < 600;
        if have(k) < i32::from(n) && !pointless {
            ask(k);
        }
    }
    if s.arts > 1 && s.keep_level > 1 && s.heads > 36 && s.led > 3 && have(GreatWork) == 0 {
        ask(GreatWork);
    }
    if s.pitch && s.side == Faction::Ayyubid && have(PitchWorks) == 0 && have(Smithy) > 0 {
        ask(PitchWorks);
    }
    let spare = if s.idle > s.heads / 6 { (s.idle / 5).max(2) } else { 0 };
    if (s.heads / 7 + s.led / 3).min(11) + spare > have(Farm) + have(Fishery) && have(Farm) < 16 {
        ask(Farm);
    }
    // Trees feed a town that has hands for little else, and please it.
    if s.arts > 0 && have(Farm) > 2 && s.heads > 20 && have(Orchard) < s.heads / 16 + spare / 3 {
        ask(Orchard);
    }
    if s.arts > 0 && s.stream && have(Farm) > 3 && have(Noria) < have(Farm) / 5 + 1 {
        ask(Noria);
    }
    if have(Farm) > have(Mill) * 4 && have(Mill) > 0 && s.flour < 250 {
        ask(Mill);
    }
    if have(Mill) > have(Bakery) || s.flour > 250 && have(Mill) > 0 && have(Bakery) < have(Mill) + 2 {
        ask(Bakery);
    }
    if s.heads > 34 && have(Barracks) < 2 {
        ask(Barracks);
    }
    out
}

/// How many of a hundred hands each calling should have.
#[derive(Clone, Copy, Debug, Default)]
pub struct Labour {
    pub heads: i32,
    pub farms: i32,
    pub shops: i32,
    /// Builders its sites can use.
    pub builders: i32,
    /// What the next things it wants are short of, and what lies in store.
    pub short: [i32; crate::goods::GOODS],
    pub stock: Goods,
    pub hungry: bool,
}

pub fn labour(l: &Labour) -> [u8; CALLINGS] {
    let heads = l.heads.max(1);
    let build = if l.builders == 0 { 0 } else { l.builders.min(heads / 3).max(1) };
    let farm = (l.farms * 3).min(if l.hungry { heads * 2 / 3 } else { heads / 2 });
    let craft = (l.shops * 2).min(heads / 5);
    let rest = (heads - build - farm - craft).max(2);
    // Hands go where a need is not yet covered by what lies in store.
    let of = |g: Good, plenty: i32| l.short[g as usize].max(0) + (plenty - l.stock.get(g)).max(0) / 2;
    let wood = of(Good::Wood, 240) + 30;
    let rock = of(Good::Stone, 120) + of(Good::Iron, 0) * 2 + of(Good::Gold, 60) + 15;
    let rocks = (rest * rock * 2 + wood + rock) / (2 * (wood + rock));
    let rocks = rocks.clamp(i32::from(rest > 3), (rest - 1).max(1));
    [farm, rest - rocks, rocks, craft, build].map(|n| n.clamp(0, 200) as u8)
}

/// Hands that find nothing to do in their calling go where there is work. For
/// each calling: how many stand idle in it and how many are at work.
pub fn shift_idle(shares: &mut [u8; CALLINGS], hands: &[(i32, i32); CALLINGS]) {
    let mut over = 0;
    let all: i32 = hands.iter().map(|h| h.0 + h.1).sum();
    for (share, &(idle, busy)) in shares.iter_mut().zip(hands) {
        // A few more at a time, or a crowd is sent to a quarry with three places.
        let most = (busy + if idle >= 2 { 1 } else { 3 + all / 12 }).clamp(0, 200) as u8;
        if *share > most {
            over += i32::from(*share - most);
            *share = most;
        }
    }
    // Wood and rock take any number; fields and shops only as many as fit.
    let open: Vec<usize> = [1, 2, 0].into_iter().filter(|&c| hands[c].0 < 2).collect();
    for n in 0..over {
        // With no work anywhere they may as well stand by the wood pile.
        let to = if open.is_empty() { 1 } else { open[n as usize % open.len()] };
        shares[to] = shares[to].saturating_add(1);
    }
}

/// A town as the mason sees it.
pub struct Town<'a, S: Site> {
    pub map: &'a GameMap,
    pub ground: &'a Ground,
    pub site: &'a S,
    /// Middle tile of the Keep.
    pub keep: Tile,
    pub front: u8,
    /// The way the door of the Keep looks.
    pub door: u8,
    pub ring: &'a [u8],
    /// Where the wall will run, sorted, and those of its tiles that are gates.
    pub wall: &'a [Tile],
    pub gates: &'a [Tile],
    pub mine: &'a [Piece],
    pub deposits: &'a [(NodeKind, V2)],
    /// A store may go out to the deposits, before the walls.
    pub outlying: bool,
}

/// Whether a tile is on the high street, which stays clear from gate to gate.
pub fn street(keep: Tile, front: u8, t: Tile) -> bool {
    let (d, n) = (STAIR_FOOT[usize::from(front % 4)], STAIR_FOOT[usize::from((front + 1) % 4)]);
    let (x, y) = (t.tx - keep.tx, t.ty - keep.ty);
    let (along, across) = (x * d.0 + y * d.1, x * n.0 + y * n.1);
    (-1..=2).contains(&across) && along.abs() <= STREET
}

/// Tiles from the wall of the Keep that stay clear before its door.
const FORECOURT: i32 = 5;

/// Whether a tile lies before the door of the Keep, where companies come out and
/// carts turn.
pub fn forecourt(keep: Tile, door: u8, t: Tile) -> bool {
    let (d, n) = (STAIR_FOOT[usize::from(door % 4)], STAIR_FOOT[usize::from((door + 1) % 4)]);
    let (x, y) = (t.tx - keep.tx, t.ty - keep.ty);
    let (along, across) = (x * d.0 + y * d.1, x * n.0 + y * n.1);
    let half = KEEP_FOOTPRINT / 2;
    across.abs() < half && (half + 1..=half + FORECOURT).contains(&along)
}

/// Which ray of the wall a tile lies nearest to.
pub fn ray_to(keep: Tile, t: Tile) -> usize {
    let (x, y) = (t.tx - keep.tx, t.ty - keep.ty);
    let quarter = (RAYS / 4) as i32;
    for q in 0..4 {
        let (d, n) = (STAIR_FOOT[q], STAIR_FOOT[(q + 1) % 4]);
        let (a, b) = (x * d.0 + y * d.1, x * n.0 + y * n.1);
        if a > 0 && b >= 0 {
            let half = quarter / 2;
            let k = if b <= a { b * half / a } else { quarter - a * half / b };
            return (q as i32 * quarter + k) as usize % RAYS;
        }
    }
    0
}

pub fn inside(keep: Tile, ring: &[u8], t: Tile) -> bool {
    let (x, y) = (t.tx - keep.tx, t.ty - keep.ty);
    ring.get(ray_to(keep, t)).is_some_and(|&r| x * x + y * y < i32::from(r) * i32::from(r))
}

impl<S: Site> Town<'_, S> {
    fn all(&self, kind: BuildingKind) -> impl Iterator<Item = V2> + '_ {
        self.mine.iter().filter(move |p| p.kind == kind).map(|p| placement::centre(p.kind, p.at, p.facing))
    }

    fn nearest(&self, kind: BuildingKind, p: V2) -> Option<Fx> {
        self.all(kind).map(|q| dist(p, q)).min()
    }

    /// Work a new store of this kind would be raised for: what no other store
    /// is close to.
    fn loose(&self, kind: BuildingKind) -> Vec<V2> {
        let kinds: &[NodeKind] = match kind {
            Store => &[NodeKind::Timber, NodeKind::Stone, NodeKind::Gold, NodeKind::Iron, NodeKind::Herd],
            Camp => &[NodeKind::Stone, NodeKind::Gold, NodeKind::Iron],
            _ => return Vec::new(),
        };
        let stores: Vec<V2> =
            self.mine.iter().filter(|m| structure_def(m.kind).store).map(|m| placement::centre(m.kind, m.at, m.facing)).collect();
        let far = |q: &V2| stores.iter().all(|s| dist2(*s, *q) > 64);
        self.deposits.iter().filter(|(k, _)| kinds.contains(k)).map(|d| d.1).filter(far).collect()
    }

    /// Mean walk from here to the nearest of these.
    fn haul(&self, p: V2, works: &[V2]) -> Fx {
        const COUNTED: usize = 8;
        let mut near = [Fx::MAX; COUNTED];
        for d in works.iter().map(|q| dist2(p, *q)).filter(|&d| d < 1600) {
            if d < near[COUNTED - 1] {
                near[COUNTED - 1] = d;
                near.sort_unstable();
            }
        }
        let far = Fx::from_num(30);
        near.iter().map(|&d| if d == Fx::MAX { far } else { crate::math::fx_sqrt(d) }).sum::<Fx>() / COUNTED as i64
    }

    /// Nobody wants to live beside a forge or a stable.
    fn stink(&self, p: V2, kinds: &[BuildingKind]) -> Fx {
        let near = kinds.iter().filter_map(|&k| self.nearest(k, p)).any(|d| d < 9);
        if near { Fx::from_num(9) } else { Fx::ZERO }
    }

    /// Fields and orchards a wheel here would be the first to water.
    fn dry_plots(&self, p: V2) -> usize {
        let plots = self.all(Farm).chain(self.all(Orchard));
        plots.filter(|&q| watered(q, std::iter::once(p)) && !watered(q, self.all(Noria))).count()
    }

    /// How near the three nearest schools lie that nobody fishes yet, or
    /// nothing where a boat would have none in reach.
    fn schools(&self, p: V2) -> Option<Fx> {
        const COUNTED: usize = 3;
        let fished = |q: V2| self.all(Fishery).any(|f| dist2(f, q) < 100);
        let fish = self.deposits.iter().filter(|d| d.0 == NodeKind::Fish && fishing::in_reach(p, d.1) && !fished(d.1));
        let mut near: Vec<Fx> = fish.map(|d| dist(p, d.1)).collect();
        near.sort_unstable();
        near.truncate(COUNTED);
        let missing = COUNTED - near.len();
        (missing < COUNTED).then(|| (near.iter().sum::<Fx>() + fishing::REACH * 2 * missing as i64) / COUNTED as i64)
    }

    /// Lower is better.
    fn score(&self, kind: BuildingKind, t: Tile, p: V2, works: &[V2]) -> Fx {
        let home = dist(p, self.keep.centre());
        let to = |k: BuildingKind| self.nearest(k, p).unwrap_or(home);
        let sheltered = self.ring.is_empty() || inside(self.keep, self.ring, t);
        let out = if sheltered { Fx::ZERO } else { Fx::from_num(12) };
        match kind {
            Farm | Orchard => {
                let soil = self.map.tile(t.step(2, 2)).soil;
                let bank = self
                    .mine
                    .iter()
                    .filter(|m| structure_def(m.kind).store)
                    .map(|m| dist(p, placement::centre(m.kind, m.at, m.facing)))
                    .min()
                    .unwrap_or(home);
                // Fields do not take the room homes want within the wall.
                bank - soil * if kind == Farm { 12 } else { 2 } + if sheltered && !self.ring.is_empty() { Fx::from_num(4) } else { Fx::ZERO }
            }
            Noria => {
                home / 4 - Fx::from_num(self.dry_plots(p) * 6)
            }
            Store | Camp => self.haul(p, works) + home / 8,
            Fishery => self.schools(p).unwrap_or(fishing::REACH * 4) + home / 3,
            Mill => to(Farm) + home / 2 + out,
            Bakery => to(Mill) * 2 + home / 2 + out,
            Smithy => home + out + self.stink(p, &[House]),
            House => to(Bakery) + home / 2 + out + self.stink(p, &[Smithy, Stable, PitchWorks]),
            Shrine | Market => to(House) + home / 2 + out,
            // Drill yards by the gate, on the side he comes from.
            Barracks | Stable | Workshop => {
                let d = STAIR_FOOT[usize::from(self.front % 4)];
                let gate = self.keep.step(d.0 * 10, d.1 * 10).centre();
                dist(p, gate) + out + if kind == Stable { self.stink(p, &[House]) } else { Fx::ZERO }
            }
            _ => home,
        }
    }

    /// Steps from the Keep to everywhere once the wall stands, as far as anybody
    /// looks for a lot and a little round about.
    fn ways(&self, look: i32) -> Steps {
        let half = KEEP_FOOTPRINT / 2;
        let foot = placement::border(Keep, self.keep.step(-half, -half), 0);
        Steps::from(foot, self.keep, look + AFIELD / 4, |t| {
            self.map.passable(Domain::Land, t) && (self.wall.binary_search(&t).is_err() || self.gates.contains(&t))
        })
    }

    /// What the way to a lot adds to its bare distance: a quay behind the wall is a
    /// long way off, however near it looks.
    fn astray(&self, ways: &Steps, kind: BuildingKind, t: Tile, p: V2) -> Fx {
        let far = placement::border(kind, t, 0).into_iter().map(|b| ways.to(b)).min().unwrap_or(u16::MAX);
        let bird = dist(p, self.keep.centre());
        // Steps go along the tiles, so half as many again are nothing out of the way.
        if far == u16::MAX { Fx::from_num(LOOK * 4) } else { (Fx::from_num(far) - bird * 3 / 2 - Fx::from_num(8)).max(Fx::ZERO) }
    }

    /// The best free lot for a building, with room to walk all round it.
    pub fn lot(&self, kind: BuildingKind) -> Option<Tile> {
        self.lots(kind, 1).first().map(|l| l.1)
    }

    /// Up to `most` good lots well apart from each other, each with how many
    /// tiles worse than the best it lies.
    pub fn lots(&self, kind: BuildingKind, most: usize) -> Vec<(Fx, Tile)> {
        let works = self.loose(kind);
        let look = if matches!(kind, Farm | Orchard | Noria | GreatWork) || kind == Store && self.outlying { AFIELD } else { LOOK };
        let mut spots: Vec<(Fx, Tile)> = Vec::with_capacity(((look + 1) * (look + 1)) as usize);
        // A quay has to touch the water, which leaves no tile to spare.
        let ways = self.ways(look);
        let stride = if matches!(structure_def(kind).needs, Need::SeaBerth | Need::Stream | Need::Shore) { 1 } else { 2 };
        for dy in (-look..=look).step_by(stride) {
            for dx in (-look..=look).step_by(stride) {
                let t = self.keep.step(dx, dy);
                let p = placement::centre(kind, t, 0);
                let ground = self.map.contains(t) && (self.map.buildable(t) || placement::is_bank(self.map, t));
                let of_use = match kind {
                    Noria => self.dry_plots(p) > 0,
                    Fishery => self.schools(p).is_some(),
                    _ => true,
                };
                if ground && of_use {
                    spots.push((self.score(kind, t, p, &works) + self.astray(&ways, kind, t, p), t));
                }
            }
        }
        spots.sort_unstable();
        let mut out: Vec<(Fx, Tile)> = Vec::with_capacity(most);
        let mut best = Fx::ZERO;
        for (score, t) in spots {
            if out.iter().any(|o| (o.1.tx - t.tx).abs().max((o.1.ty - t.ty).abs()) < APART) || !self.free(kind, t) {
                continue;
            }
            if out.is_empty() {
                best = score;
            }
            out.push((score - best, t));
            if out.len() >= most {
                break;
            }
        }
        out
    }

    fn free(&self, kind: BuildingKind, at: Tile) -> bool {
        let (w, d) = structure_def(kind).size;
        let roomy = (-1..=d).all(|y| {
            (-1..=w).all(|x| {
                let t = at.step(x, y);
                let core = (0..d).contains(&y) && (0..w).contains(&x);
                let built = self.site.piece(t).is_some_and(|(k, _)| k != Road);
                !(built || core && (street(self.keep, self.front, t) || forecourt(self.keep, self.door, t) || self.map.tile(t).road) || self.wall.binary_search(&t).is_ok())
            })
        });
        roomy
            && placement::covered(kind, at, 0).all(|t| self.ground.deposit(t).is_none())
            && placement::check(self.map, self.site, kind, at, 0).is_ok()
    }
}

/// The quarter the high street should run to: where the road comes in or toward
/// the enemy if there is open ground for it, else wherever there is.
pub fn front(map: &GameMap, keep: Tile, toward: V2) -> u8 {
    let way = toward.sub(keep.centre());
    (0..4u8)
        .max_by_key(|&q| {
            let (d, n) = (STAIR_FOOT[usize::from(q)], STAIR_FOOT[usize::from((q + 1) % 4)]);
            let clear = (KEEP_FOOTPRINT / 2 + 1..STREET)
                .take_while(|&k| (-1..=1).all(|a| map.buildable(keep.step(d.0 * k + n.0 * a, d.1 * k + n.1 * a))))
                .count() as i64;
            let facing = way.x * i64::from(d.0) + way.y * i64::from(d.1);
            let len = way.len().max(Fx::ONE);
            // A gate across the road that is there already costs nobody a detour.
            let road = (8..STREET).any(|k| {
                let side = k / 3;
                (-side..=side).map(|a| keep.step(d.0 * k + n.0 * a, d.1 * k + n.1 * a)).any(|t| map.contains(t) && map.tile(t).road)
            });
            let road = Fx::from_num(if road { 12 } else { 0 });
            (Fx::from_num(clear.min(22)) + facing / len * 10 + road, std::cmp::Reverse(q))
        })
        .unwrap_or(0)
}

/// Radii he wants between Keep and wall: near, wanted, far.
pub fn girth(c: &Character) -> (i32, i32, i32) {
    let edge = KEEP_FOOTPRINT / 2;
    let want = edge + 12 + i32::from(c.stone) / 18;
    (edge + 10, want, LOOK - 1)
}

#[cfg(test)]
mod tests {
    use super::super::character::character;
    use super::super::castle;
    use super::*;

    struct Plot {
        pieces: Vec<Piece>,
        anchors: Vec<V2>,
    }

    impl Site for Plot {
        fn piece(&self, t: Tile) -> Option<(BuildingKind, bool)> {
            let on = |p: &&Piece| placement::covered(p.kind, p.at, p.facing).any(|c| c == t);
            self.pieces.iter().find(on).map(|p| (p.kind, true))
        }
        fn deposit(&self, _: Tile) -> Option<NodeKind> {
            None
        }
        fn has(&self, kind: BuildingKind) -> bool {
            self.pieces.iter().any(|p| p.kind == kind)
        }
        fn anchors(&self) -> &[V2] {
            &self.anchors
        }
    }

    const KEEP: Tile = Tile::new(48, 48);

    fn state(persona: Persona) -> State {
        State {
            side: Faction::Crusader,
            persona,
            have: [0; KINDS],
            standing: [0; KINDS],
            heads: 8,
            led: 1,
            stone: true,
            beds: 10,
            keep_level: 1,
            iron: true,
            arms: 40,
            bread: 400,
            flour: 0,
            pitch: false,
            herds: 0,
            fish: 0,
            stream: false,
            felled: false,
            crammed: false,
            idle: 0,
            secs: 0,
            isle: false,
            strait: false,
            arts: 2,
        }
    }

    /// Build a town of `n` pieces, everything finished at once.
    fn grow(persona: Persona, n: usize) -> (Vec<Piece>, u8) {
        let map = GameMap::from_ascii(&format!("{}\n", ".".repeat(96)).repeat(96));
        let ground = Ground::lay(&map);
        let ch = character(Faction::Crusader, persona);
        let front = front(&map, KEEP, Tile::new(90, 48).centre());
        let ring = castle::ring(KEEP, girth(ch), &[0; RAYS], |_| castle::Plot::Free).unwrap();
        let works = castle::works(KEEP, &castle::gated(KEEP, front, ring.clone(), |_| castle::Plot::Free), |_| castle::Plot::Free);
        let mut plot = Plot {
            pieces: vec![Piece { kind: Keep, at: placement::astride(Keep, KEEP, 0), facing: 0 }],
            anchors: vec![KEEP.centre()],
        };
        let mut s = state(persona);
        let deposits = [(NodeKind::Timber, Tile::new(70, 60).centre()), (NodeKind::Stone, Tile::new(30, 30).centre())];
        for _ in 0..n {
            s.have = [0; KINDS];
            plot.pieces.iter().for_each(|p| s.have[p.kind as usize] += 1);
            s.standing = s.have;
            s.beds = 10 + 6 * i32::from(s.have[House as usize]);
            s.heads = s.beds * 2 / 3;
            let town = Town {
                map: &map,
                ground: &ground,
                site: &plot,
                keep: KEEP,
                front,
                door: 0,
                ring: &ring,
                wall: &works.bricks,
                gates: &[],
                mine: &plot.pieces,
                deposits: &deposits,
                outlying: false,
            };
            let Some(&kind) = wants(&s).first() else { break };
            let at = town.lot(kind).unwrap_or_else(|| panic!("no lot for {kind:?}"));
            plot.anchors.push(placement::centre(kind, at, 0));
            plot.pieces.push(Piece { kind, at, facing: 0 });
        }
        (plot.pieces, front)
    }

    #[test]
    fn the_high_street_stays_clear_and_every_house_can_be_walked_round() {
        for &persona in Persona::ALL {
            let (town, front) = grow(persona, 24);
            let tiles: Vec<Tile> = town[1..].iter().flat_map(|p| placement::covered(p.kind, p.at, 0)).collect();
            assert!(tiles.iter().all(|&t| !street(KEEP, front, t)), "{persona:?} built on the street");
            for (i, p) in town[1..].iter().enumerate() {
                for t in placement::border(p.kind, p.at, 0) {
                    let other = town[1..].iter().enumerate().any(|(j, q)| j != i && placement::covered(q.kind, q.at, 0).any(|c| c == t));
                    assert!(!other, "{persona:?}: {:?} touches a neighbour", p.kind);
                }
            }
        }
    }

    #[test]
    fn a_fishery_stands_on_the_shore_where_the_schools_are() {
        let mut rows = vec![".".repeat(60) + &"~".repeat(36); 96];
        let schools = [(64, 30), (66, 34), (65, 62)];
        for (x, y) in schools {
            rows[y].replace_range(x..=x, "F");
        }
        let map = GameMap::from_ascii(&(rows.join("\n") + "\n"));
        let deposits: Vec<(NodeKind, V2)> = map.nodes().iter().map(|n| (n.kind, n.pos)).collect();
        assert_eq!(deposits.len(), 3);
        let ground = Ground::lay(&map);
        let plot = Plot { pieces: vec![Piece { kind: Keep, at: placement::astride(Keep, KEEP, 0), facing: 0 }], anchors: vec![KEEP.centre()] };
        let ring = castle::ring(KEEP, girth(character(Faction::Crusader, Persona::Steward)), &[0; RAYS], |_| castle::Plot::Free).unwrap();
        let mut town = Town {
            map: &map, ground: &ground, site: &plot, keep: KEEP, front: 0, door: 0, ring: &ring, wall: &[], gates: &[],
            mine: &plot.pieces, deposits: &deposits, outlying: false,
        };
        let at = town.lot(Fishery).expect("a shore with schools before it");
        assert!((24..42).contains(&at.ty) && at.tx > 54, "{at:?}");
        town.deposits = &[];
        assert_eq!(town.lot(Fishery), None, "nobody fishes empty water");

        let mut s = state(Persona::Steward);
        (s.have[Farm as usize], s.have[House as usize], s.fish) = (1, 1, 3);
        s.standing = s.have;
        assert!(wants(&s).contains(&Fishery));
        s.fish = 0;
        assert!(!wants(&s).contains(&Fishery));
    }

    #[test]
    fn the_baker_lives_next_to_the_miller() {
        let (town, _) = grow(Persona::Steward, 16);
        let of = |k: BuildingKind| town.iter().find(|p| p.kind == k).map(|p| placement::centre(p.kind, p.at, 0)).unwrap();
        assert!(dist(of(Mill), of(Bakery)) < 8);
        assert!(dist(of(Mill), of(Farm)) < 16);
    }

    #[test]
    fn a_quay_is_sited_where_the_wall_leaves_a_way_to_it() {
        // Water to the west, near, and to the east, further off.
        let row = format!("{}{}{}\n", "~".repeat(30), ".".repeat(42), "~".repeat(24));
        let sea = format!("{}\n", "~".repeat(96)).repeat(4);
        let map = GameMap::from_ascii(&format!("{sea}{}", row.repeat(92)));
        let ground = Ground::lay(&map);
        let plot = Plot { pieces: vec![Piece { kind: Keep, at: placement::astride(Keep, KEEP, 0), facing: 0 }], anchors: vec![KEEP.centre()] };
        let town = |wall| Town {
            map: &map,
            ground: &ground,
            site: &plot,
            keep: KEEP,
            front: 0,
            door: 0,
            ring: &[],
            wall,
            gates: &[],
            mine: &plot.pieces,
            deposits: &[],
            outlying: false,
        };
        assert!(town(&[]).lot(Harbour).unwrap().tx < KEEP.tx);
        let mut wall: Vec<Tile> = (0..96).map(|y| Tile::new(38, y)).collect();
        wall.sort_unstable();
        let lots = town(&wall).lots(Harbour, 4);
        assert!(lots[0].1.tx > KEEP.tx, "the near shore lies behind the wall: {lots:?}");
    }

    #[test]
    fn a_crusader_without_arms_raises_horse_that_needs_none() {
        let mut s = State { have: [0; KINDS], standing: [0; KINDS], ..state(Persona::Steward) };
        (s.side, s.arms, s.beds, s.heads) = (Faction::Crusader, 0, 30, 14);
        for (k, n) in [(Farm, 2), (House, 3), (Store, 1), (Barracks, 1)] {
            (s.have[k as usize], s.standing[k as usize]) = (n, n);
        }
        assert_eq!(wants(&s)[0], Stable);
        assert_ne!(wants(&State { arms: 40, ..s })[0], Stable);
        assert_ne!(wants(&State { side: Faction::Ayyubid, ..s })[0], Stable);
    }

    #[test]
    fn a_store_goes_out_to_the_woods_when_those_at_hand_are_felled() {
        let mut s = State { felled: true, ..state(Persona::Steward) };
        s.have[Store as usize] = 3;
        assert!(wants(&s).contains(&Store));
        s.have[Store as usize] = MOST_STORES as u8;
        assert!(!wants(&s).contains(&Store));

        let map = GameMap::from_ascii(&format!("{}\n", ".".repeat(96)).repeat(96));
        let ground = Ground::lay(&map);
        let site = Plot { pieces: Vec::new(), anchors: vec![KEEP.centre(), KEEP.step(20, 0).centre()] };
        let grove: Vec<(NodeKind, V2)> = (0..12).map(|k| (NodeKind::Timber, KEEP.step(38 + k % 3, k / 3).centre())).collect();
        let town = |outlying| Town {
            map: &map,
            ground: &ground,
            site: &site,
            keep: KEEP,
            front: 0,
            door: 0,
            ring: &[],
            wall: &[],
            gates: &[],
            mine: &[],
            deposits: &grove,
            outlying,
        };
        let walk = |t: Tile| dist(placement::centre(Store, t, 0), grove[0].1);
        assert!(walk(town(true).lot(Store).unwrap()) < 6);
        assert!(walk(town(false).lot(Store).unwrap()) > 8);
    }

    #[test]
    fn lords_build_for_what_they_are() {
        let at = |persona, kind| grow(persona, 16).0.iter().position(|p| p.kind == kind).unwrap_or(99);
        assert!(at(Persona::Zealot, Barracks) < at(Persona::Steward, Barracks));
        assert!(at(Persona::Raider, Stable) < at(Persona::Besieger, Stable));
    }

    #[test]
    fn hands_go_where_something_is_short() {
        let mut l = Labour { heads: 20, farms: 2, shops: 0, builders: 2, ..Labour::default() };
        let even = labour(&l);
        l.short[Good::Stone as usize] = 200;
        let stone = labour(&l);
        assert!(stone[2] > even[2] && stone[1] < even[1] && stone[1] >= 1);
        assert_eq!(even.iter().map(|&n| i32::from(n)).sum::<i32>(), 20);
    }

    #[test]
    fn nobody_is_kept_at_a_trade_that_has_no_work() {
        let mut shares = [10, 6, 20, 2, 2];
        shift_idle(&mut shares, &[(0, 10), (0, 6), (17, 3), (1, 1), (0, 2)]);
        assert_eq!(shares, [18, 14, 4, 2, 2]);
        let mut fine = [10, 6, 20, 2, 2];
        shift_idle(&mut fine, &[(1, 9), (0, 6), (0, 20), (0, 2), (0, 2)]);
        assert_eq!(fine, [10, 6, 20, 2, 2]);
    }

    #[test]
    fn inside_the_ring_means_inside() {
        let ring = [15u8; RAYS];
        assert!(inside(KEEP, &ring, KEEP.step(9, 9)) && !inside(KEEP, &ring, KEEP.step(12, 12)));
        assert!(!inside(KEEP, &ring, KEEP.step(0, 16)) && inside(KEEP, &ring, KEEP.step(-14, 0)));
    }
}
