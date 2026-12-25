//! Who fights whom, and what comes of it. Companies turn to the enemy their
//! orders let them meet; every man picks his own opponent among those he can get at.

use super::roster::{Band, Man, Roster};
use crate::commands::HONOURS_AT;
use crate::*;
use bevy_platform::collections::HashMap;
use saladin_sim::combat::{self, blow};
use saladin_sim::formation::{facing_multiplier, is_frontal, is_rear, places};
use saladin_sim::pathfinding::clear_straight_line;
use saladin_sim::structures::Footing;
use saladin_sim::{
    ArmorClass, CompanyKind, DamageType, Domain, Drill, Fx, Layer, Order, Role, Shape, Task,
    Tile, battle_line, company_def, dist, dist2, fx, hash2_u32,
};

/// Whatever reaches this far leaves the hand.
pub(super) const THROW: Fx = fx!("3");

/// Ticks a company stands before an enemy it cannot get at, and how long it then
/// leaves him alone.
const PATIENCE: u64 = 3 * TICKS_PER_SECOND;
const GRUDGE: u64 = 15 * TICKS_PER_SECOND;

/// Men who serve no realm share nobody's eyes and have only their own.
const TOWNSMEN_WATCH: Fx = fx!("8");

/// Hurt done to one man or beast this tick. Whatever harms people, a siege
/// included, puts it here before `fight` runs, and it is dealt out there.
#[derive(Clone, Copy, Debug)]
pub struct Wound {
    pub to: u64,
    /// The company or player's leader who did it, or zero.
    pub by: u64,
    pub hurt: i32,
}

/// Emptied every time `fight` runs, so only what runs on the same ticks may fill it.
#[derive(Resource, Default)]
pub struct Wounds(pub Vec<Wound>);

/// What a company went through in one fight tick, for its nerve.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shock {
    pub company: u64,
    pub struck: bool,
    pub dead: u8,
    pub flank: bool,
    pub rear: bool,
    /// Ridden down, ridden onto set spears, or set alight.
    pub ridden: bool,
}

/// Rebuilt every time `fight` runs.
#[derive(Resource, Default)]
pub struct Shocks {
    pub of: Vec<Shock>,
    /// Teams whose commander fell, and where.
    pub leaders: Vec<(u8, V2)>,
}

impl Shocks {
    fn on(&mut self, company: u64) -> &mut Shock {
        let i = self.of.iter().position(|s| s.company == company).unwrap_or_else(|| {
            self.of.push(Shock { company, ..Shock::default() });
            self.of.len() - 1
        });
        &mut self.of[i]
    }
}

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems((super::sea::grapple, fight).chain().in_set(super::Blows::Men));
}

/// What a company's orders let it do about an enemy.
#[derive(Clone, Copy)]
struct Temper {
    /// Turns to enemies nearer than this.
    seek: Fx,
    /// Follows them this far from where it stood.
    pursue: Fx,
    /// Men leave their places for an enemy this near.
    lunge: Fx,
    /// Reach beyond what the arm is known for.
    longer: Fx,
    strikes: bool,
    /// Stands firm enough to shoot on foot.
    steady: bool,
    braced: bool,
    charges: bool,
    order: Order,
    heading: u8,
    files: u8,
    anchor: V2,
}

impl Temper {
    fn of(world: &World, band: &Band) -> Option<Temper> {
        let e = band.entity;
        let order = world.get::<Orders>(e)?.now;
        let (route, drill, contact) = (world.get::<Route>(e)?, world.get::<DrillState>(e)?, world.get::<Contact>(e)?);
        let def = company_def(band.kind);
        let longer = super::council::longer_throw(world, band.owner, band.kind);
        let far = if def.range >= THROW { def.range + longer } else { Fx::ZERO };
        let flees = world.get::<Nerve>(e)?.broken || order.task == Task::Withdraw || drill.drill == Drill::Feign;
        // A hull carries no arms, a ram is no use against a man, and an engine that
        // has a wall to break throws at nothing else.
        let idle_hands = def.attack == 0
            || band.kind == CompanyKind::Ram
            || (def.role == Role::Engine
                && order.task == Task::Attack
                && get::<Building>(world, order.subject).is_some());
        let on_the_way = !route.arrived && contact.foe == 0;
        let (seek, pursue, lunge) = match order.task {
            _ if flees || idle_hands => (Fx::ZERO, Fx::ZERO, Fx::ZERO),
            Task::Hold => (fx!("4") + far, Fx::MAX, places(2, 1)),
            _ if drill.drill == Drill::Brace => (fx!("4") + far, Fx::MAX, Fx::ZERO),
            _ if route.layer == Layer::Walkway => (fx!("1") + far, fx!("8"), places(3, 1)),
            Task::March | Task::Occupy | Task::Fill if on_the_way => (Fx::ZERO, Fx::ZERO, Fx::ZERO),
            Task::Advance | Task::Patrol | Task::Attack => (fx!("8") + far, fx!("16"), places(4, 1)),
            _ => (fx!("5") + far, fx!("8"), places(3, 1)),
        };
        Some(Temper {
            seek,
            pursue,
            lunge,
            longer,
            strikes: !flees && !idle_hands,
            steady: route.arrived || contact.locked || drill.drill == Drill::Brace,
            braced: drill.drill == Drill::Brace && !flees,
            charges: drill.drill == Drill::Charge && !flees,
            order,
            heading: route.heading,
            files: route.files,
            anchor: route.anchor,
        })
    }
}

/// What a man fights with.
#[derive(Clone, Copy)]
struct Arms {
    attack: i32,
    damage: DamageType,
    armor: ArmorClass,
    beat: u8,
    range: Fx,
    missile: bool,
    flat: bool,
    mounted: bool,
    charge: Fx,
}

const LEADER: Arms = Arms {
    attack: 18,
    damage: DamageType::Slash,
    armor: ArmorClass::Mail,
    beat: 5,
    range: saladin_sim::scale::span("sabre"),
    missile: false,
    flat: false,
    mounted: true,
    charge: Fx::ONE,
};

fn arms_of(m: &Man) -> Arms {
    if m.company == 0 {
        return LEADER;
    }
    let d = company_def(m.soldier.kind);
    Arms {
        attack: d.attack,
        damage: d.damage,
        armor: d.armor,
        beat: d.strike_ticks,
        range: d.range,
        missile: d.range >= THROW,
        flat: m.soldier.kind == CompanyKind::Crossbows,
        mounted: d.role == Role::Horse,
        charge: d.charge,
    }
}

/// People at work, who can be ridden down but do not fight.
#[derive(Clone, Copy)]
struct Prey {
    id: u64,
    team: u8,
    at: V2,
}

#[derive(Default)]
struct Scratch {
    roster: Roster,
    tempers: Vec<Option<Temper>>,
    contacts: Vec<Contact>,
    prey: Vec<Prey>,
    /// Where each man is in the roster.
    index: HashMap<u64, usize>,
    pressed: Vec<u8>,
    foes: Vec<usize>,
    targets: Vec<(u64, bool)>,
}

fn fight(world: &mut World, mut scratch: Local<Scratch>) {
    let s = &mut *scratch;
    let map = world.resource::<Map>().clone();
    s.roster.call(world);
    world.resource_mut::<Shocks>().of.clear();
    world.resource_mut::<Shocks>().leaders.clear();
    s.tempers.clear();
    s.tempers.extend(s.roster.bands.iter().map(|b| Temper::of(world, b)));
    s.index.clear();
    s.index.extend(s.roster.men.iter().enumerate().map(|(i, m)| (m.id, i)));
    find_prey(world, s);
    turn_to_foes(world, s);
    pick_targets(world, &map, s);
    let mut wounds = std::mem::take(&mut world.resource_mut::<Wounds>().0);
    strike(world, &map, s, &mut wounds);
    deal_out(world, s, &mut wounds);
    wounds.clear();
    world.resource_mut::<Wounds>().0 = wounds;
}

fn find_prey(world: &mut World, s: &mut Scratch) {
    s.prey.clear();
    let mut all = world.query_filtered::<(&GameId, &Owner, &Body), (Or<(With<Settler>, With<Caravan>)>, Without<Housed>)>();
    s.prey.extend(all.iter(world).map(|(id, o, b)| Prey {
        id: id.0,
        team: get::<Realm>(world, o.0).map_or(works::NEUTRAL, |r| r.team),
        at: b.pos,
    }));
    s.prey.sort_unstable_by_key(|p| p.id);
}

/// A man further than this from the middle of his company is away from it, and
/// what he is near to is no business of the rest.
const GIRTH: Fx = fx!("8");

/// Open ground between two companies, by their middles and their spread.
fn gap(a: &Band, b: &Band) -> Fx {
    (dist(a.middle, b.middle) - a.spread - b.spread).max(Fx::ZERO)
}

/// Every company looks for the enemy it should be minding.
fn turn_to_foes(world: &mut World, s: &mut Scratch) {
    let tick = world.resource::<Tick>().0;
    s.contacts.clear();
    for (n, band) in s.roster.bands.iter().enumerate() {
        let mut old = world.get::<Contact>(band.entity).copied().unwrap_or_default();
        let Some(t) = s.tempers[n] else {
            s.contacts.push(old);
            continue;
        };
        let post = if old.foe == 0 { t.anchor } else { old.post };
        let named = if t.order.task == Task::Attack { t.order.subject } else { 0 };
        if old.foe != 0 && old.foe != named {
            // It has gone as near as it can and stands there. Whoever sits where
            // nobody gets at him does not keep a company from its business.
            let stands = world
                .get::<Route>(band.entity)
                .is_some_and(|r| r.arrived && r.order.is_some_and(|o| o.subject == old.foe));
            if !stands {
                old.tried = tick;
            } else if tick > old.tried + PATIENCE {
                (old.shunned, old.until) = (old.foe, tick + GRUDGE);
            }
        }
        let shunned = |id: u64| id == old.shunned && id != named && tick < old.until;
        let mut best: Option<(Fx, u64, V2)> = None;
        let mut offer = |score: Fx, id: u64, at: V2| {
            if best.is_none_or(|b| (score, id) < (b.0, b.1)) {
                best = Some((score, id, at));
            }
        };
        let melee = company_def(band.kind).range < THROW;
        let own = s.roster.men[band.from].body.layer;
        // Out of this company's reach, near as he may be.
        let apart = |layer: Layer, at: V2| {
            if layer != own {
                return melee;
            }
            own == Layer::Ground && !lobs(band.kind) && walled_off(world, band.team, band.middle, at)
        };
        if t.seek > Fx::ZERO {
            for foe in &s.roster.bands {
                if foe.team == band.team || shunned(foe.id) {
                    continue;
                }
                let gap = (dist(band.middle, foe.middle) - band.spread.min(GIRTH) - foe.spread.min(GIRTH)).max(Fx::ZERO);
                let is_named = foe.id == named;
                let held = foe.id == old.foe;
                let limit = if held { t.seek + fx!("3") } else { t.seek };
                if !is_named && (gap > limit || dist2(foe.middle, post) > t.pursue.min(fx!("90")) * t.pursue.min(fx!("90"))) {
                    continue;
                }
                if !seen(world, band.team, foe, gap) {
                    continue;
                }
                if !is_named && apart(s.roster.men[foe.from].body.layer, foe.middle) {
                    continue;
                }
                let running = world.get::<Nerve>(foe.entity).is_some_and(|n| n.broken);
                let mut score = gap;
                score += if running { fx!("5") } else { Fx::ZERO };
                score -= if is_named { fx!("100") } else if held { fx!("2") } else { Fx::ZERO };
                offer(score, foe.id, foe.middle);
            }
            for m in &s.roster.men[s.roster.leaders..] {
                let gap = dist(m.body.pos, band.middle) - band.spread.min(GIRTH);
                if m.team != band.team && !shunned(m.id) && (m.id == named || gap <= t.seek && !apart(m.body.layer, m.body.pos)) {
                    offer(if m.id == named { fx!("-100") } else { gap + fx!("1") }, m.id, m.body.pos);
                }
            }
            for p in s.prey.iter().filter(|p| p.team != band.team && !shunned(p.id)) {
                let gap = dist(p.at, band.middle) - band.spread.min(GIRTH);
                if p.id == named || gap <= t.seek && t.order.task != Task::Hold && !apart(Layer::Ground, p.at) {
                    offer(if p.id == named { fx!("-100") } else { gap + fx!("10") }, p.id, p.at);
                }
            }
        }
        s.contacts.push(match best {
            Some((_, foe, at)) => Contact {
                foe,
                at,
                post,
                locked: old.locked && old.foe != 0,
                tried: if foe == old.foe { old.tried } else { tick },
                ..old
            },
            None => Contact { shunned: old.shunned, until: old.until, ..Contact::default() },
        });
    }
}

/// Whether a company is known to be there. Nobody hides at spear's length.
fn seen(world: &World, team: u8, foe: &Band, gap: Fx) -> bool {
    let watch = if team == works::NEUTRAL { TOWNSMEN_WATCH } else { fx!("3") };
    gap <= watch || world.resource::<Vision>().spots(team, foe.id)
}

/// Engines throw over whatever is in the way.
fn lobs(kind: CompanyKind) -> bool {
    kind == CompanyKind::Mangonel
}

/// Whether a wall stands between two places on the ground. It stops arrows as
/// well as men: to shoot over it one of the two must be up on something.
pub(super) fn walled_off(world: &World, team: u8, a: V2, b: V2) -> bool {
    let works = world.resource::<Works>();
    let open = |x, y| {
        works.met_by(team, Tile::new(x, y)).is_none_or(|w| match w.footing {
            Footing::Walkway(_) | Footing::Climb(_) => false,
            Footing::Gate(_) => w.open,
            _ => true,
        })
    };
    !clear_straight_line(&open, a, b)
}

/// How high he shoots from: a deck rides on the water, not on the bed.
fn height(map: &Map, m: &Man) -> Fx {
    let deck = m.company != 0 && company_def(m.soldier.kind).role == Role::Hull;
    let water = map.water(m.body.pos).filter(|_| deck).map(|w| w + Fx::ONE);
    water.unwrap_or_else(|| map.ground(m.body.pos))
}

/// Extra reach of a bowman from where he stands.
fn vantage(world: &World, map: &Map, m: &Man, foe: V2) -> Fx {
    world.resource::<Works>().vantage(Tile::under(m.body.pos), m.body.layer).range
        + combat::height_reach(height(map, m) - map.ground(foe).max(map.water(foe).unwrap_or(Fx::MIN)))
}

/// Whether two men at arm's length can get at each other.
fn face_to_face(world: &World, map: &Map, a: &Man, b: V2, layer: Layer) -> bool {
    let works = world.resource::<Works>();
    let (from, to) = (Tile::under(a.body.pos), Tile::under(b));
    if a.body.layer != layer {
        return works.in_touch((from, a.body.layer), (to, layer));
    }
    let domain = company_def(a.soldier.kind).domain;
    let open = |x, y| {
        let t = Tile::new(x, y);
        map.passable(domain, t) && (works.may_stand(a.team, t, layer, false) || t == to || t == from)
    };
    clear_straight_line(&open, a.body.pos, b)
}

/// Every man picks an opponent he can get at, sparing one already beset.
fn pick_targets(world: &mut World, map: &Map, s: &mut Scratch) {
    s.pressed.clear();
    s.pressed.resize(s.roster.men.len(), 0);
    for m in &s.roster.men {
        if let Some(&i) = s.index.get(&m.soldier.target) {
            s.pressed[i] = s.pressed[i].saturating_add(1);
        }
    }
    s.targets.clear();
    s.targets.resize(s.roster.men.len(), (0, false));
    for n in 0..s.roster.bands.len() {
        let band = s.roster.bands[n];
        let Some(t) = s.tempers[n].filter(|t| t.strikes) else {
            s.contacts[n].locked = false;
            continue;
        };
        let reach = company_def(band.kind).range + t.longer + places(1, 1);
        let look = t.lunge.max(reach) + if reach > fx!("4") { fx!("5") } else { Fx::ZERO };
        s.foes.clear();
        s.foes.extend((0..s.roster.bands.len()).filter(|&f| {
            let foe = &s.roster.bands[f];
            let gap = gap(&band, foe);
            foe.team != band.team && gap <= look && seen(world, band.team, foe, gap)
        }));
        let contact = s.contacts[n];
        let mut engaged = 0;
        for i in band.men() {
            s.targets[i] = pick(world, map, s, i, &t, contact.foe);
            engaged += usize::from(s.targets[i].1);
        }
        let men = band.to - band.from;
        let share = if reach > fx!("4") { men.div_ceil(2) } else { men.div_ceil(5) };
        // Once locked it takes an empty front to let go, or the line would jerk.
        let enough = if contact.locked { engaged > 0 } else { engaged >= share };
        s.contacts[n].locked = contact.foe != 0 && enough;
        if engaged > 0 {
            s.contacts[n].tried = world.resource::<Tick>().0;
        }
    }
    for i in s.roster.leaders..s.roster.men.len() {
        let m = s.roster.men[i];
        s.foes.clear();
        s.foes.extend((0..s.roster.bands.len()).filter(|&f| {
            let foe = &s.roster.bands[f];
            foe.team != m.team && dist(foe.middle, m.body.pos) - foe.spread < places(3, 1)
        }));
        let t = Temper {
            seek: Fx::ZERO,
            pursue: Fx::ZERO,
            lunge: places(5, 3),
            longer: Fx::ZERO,
            strikes: true,
            steady: true,
            braced: false,
            charges: false,
            order: Order::stand(m.body.pos, m.body.heading, 0),
            heading: m.body.heading,
            files: 1,
            anchor: m.body.pos,
        };
        s.targets[i] = pick(world, map, s, i, &t, 0);
    }
    for (band, contact) in s.roster.bands.iter().zip(&s.contacts) {
        if let Some(mut c) = world.get_mut::<Contact>(band.entity)
            && *c != *contact
        {
            *c = *contact;
        }
    }
}

/// The best opponent for one man, and whether he can be struck from here.
fn pick(world: &World, map: &Map, s: &Scratch, i: usize, t: &Temper, foe: u64) -> (u64, bool) {
    let m = &s.roster.men[i];
    let mut arms = arms_of(m);
    arms.range += t.longer;
    let most = if arms.missile { arms.range + fx!("4") } else { t.lunge.max(arms.range + places(1, 2)) };
    let mut best: Option<(Fx, u64, bool)> = None;
    let mut consider = |id: u64, at: V2, layer: Layer, radius: Fx, handicap: Fx| {
        let d2 = dist2(at, m.body.pos);
        if d2 > (most + radius) * (most + radius) || !arms.missile && layer != m.body.layer && d2 > fx!("2.6") {
            return;
        }
        let gap = saladin_sim::fx_sqrt(d2);
        let score = gap + handicap - if id == m.soldier.target { places(4, 5) } else { Fx::ZERO };
        if best.is_some_and(|b| (b.0, b.1) <= (score, id)) {
            return;
        }
        let reach = arms.range + radius + if arms.missile { vantage(world, map, m, at) } else { Fx::ZERO };
        let within = gap <= reach;
        let level = m.body.layer == Layer::Ground && layer == Layer::Ground;
        let barred = if arms.missile {
            !within || level && !lobs(m.soldier.kind) && walled_off(world, m.team, m.body.pos, at)
        } else {
            !face_to_face(world, map, m, at, layer)
        };
        if barred {
            return;
        }
        best = Some((score, id, within));
    };
    for &f in &s.foes {
        let band = &s.roster.bands[f];
        let wanted = if band.id == foe { Fx::ZERO } else { places(1, 1) };
        for j in band.men() {
            let o = &s.roster.men[j];
            let own = u8::from(o.id == m.soldier.target);
            let crowd = Fx::from_num(s.pressed[j].saturating_sub(own));
            // Swordsmen share out their enemies, volleys fall together.
            let spread = if arms.missile { Fx::ZERO } else { crowd * places(2, 3) };
            consider(o.id, o.body.pos, o.body.layer, o.radius, wanted + spread);
        }
    }
    for o in s.roster.men[s.roster.leaders..].iter().filter(|o| o.team != m.team) {
        let wanted = if o.id == foe { Fx::ZERO } else { places(1, 1) };
        consider(o.id, o.body.pos, o.body.layer, o.radius, wanted);
    }
    if s.foes.is_empty() && t.order.task != Task::Hold {
        for p in s.prey.iter().filter(|p| p.team != m.team) {
            consider(p.id, p.at, Layer::Ground, saladin_sim::scale::span("elbows"), places(2, 1));
        }
    }
    best.map_or((0, false), |b| (b.1, b.2))
}

fn strike(world: &mut World, map: &Map, s: &mut Scratch, wounds: &mut Vec<Wound>) {
    let tick = world.resource::<Tick>().0;
    for i in 0..s.roster.men.len() {
        let mut m = s.roster.men[i];
        let (target, within) = s.targets[i];
        let new = target != m.soldier.target;
        m.soldier.target = target;
        m.soldier.cooldown = m.soldier.cooldown.saturating_sub(1);
        if m.soldier.down > 0 {
            s.roster.men[i].soldier = m.soldier;
            continue;
        }
        let arms = arms_of(&m);
        let t = s.tempers.get(m.band).copied().flatten();
        let steady = t.is_none_or(|t| t.steady);
        let hull = m.company != 0 && company_def(m.soldier.kind).role == Role::Hull;
        let close = arms.missile && !hull && within && distance_to(s, target, m.body.pos).is_some_and(|d| d < places(3, 2));
        let looses = arms.missile && !close;
        if new && looses && m.soldier.cooldown == 0 {
            // Bowmen who find a mark together do not all loose together.
            m.soldier.cooldown = (luck(m.id, tick, 7) % 4) as u8;
        }
        if within && m.soldier.cooldown == 0 && (!looses || steady || arms.mounted) {
            m.soldier.cooldown = if close { 5 } else { arms.beat };
            if !looses {
                // No two men swing in time for long.
                m.soldier.cooldown = (m.soldier.cooldown + (luck(m.id, tick, 9) % 3) as u8).saturating_sub(1).max(1);
            }
            if looses {
                loose(world, map, s, &m, &arms, steady, wounds);
            } else {
                let ridden = hit(world, map, s, &mut m, &arms, close, wounds);
                if let Some(j) = ridden.filter(|_| arms.mounted) {
                    m.soldier.run = combat::RIDES_ON;
                    throw_down(world, map, s, &m, j);
                }
            }
        }
        s.roster.men[i].soldier = m.soldier;
        if m.company != 0
            && let Some(mut soldier) = world.get_mut::<Soldier>(m.entity)
            && *soldier != m.soldier
        {
            *soldier = m.soldier;
        }
    }
}

fn distance_to(s: &Scratch, id: u64, from: V2) -> Option<Fx> {
    if let Some(&j) = s.index.get(&id) {
        return Some(dist(s.roster.men[j].body.pos, from));
    }
    s.prey.binary_search_by_key(&id, |p| p.id).ok().map(|i| dist(s.prey[i].at, from))
}

/// Whether a company's front is turned to where another comes from.
fn faces(t: &Temper, own: V2, from: V2) -> bool {
    t.order.shape == Shape::Square || is_frontal(t.heading, own, from)
}

/// A blow hand to hand. Returns the man struck when a charge struck him.
fn hit(world: &mut World, map: &Map, s: &Scratch, m: &mut Man, arms: &Arms, knife: bool, wounds: &mut Vec<Wound>) -> Option<usize> {
    let by = if m.company != 0 { m.company } else { m.id };
    let attack = match knife {
        true if s.index.get(&m.soldier.target).is_some_and(|&j| {
            let foe = &s.roster.men[j];
            m.company != 0 && foe.company != 0 && company_def(m.soldier.kind).rides_down(foe.soldier.kind)
        }) => combat::RIDES_DOWN,
        true if arms.mounted => combat::SABRE,
        true => combat::KNIFE,
        false => arms.attack,
    };
    let kind = if knife { DamageType::Slash } else { arms.damage };
    let Some(&j) = s.index.get(&m.soldier.target) else {
        wounds.push(Wound { to: m.soldier.target, by, hurt: blow(attack, kind, ArmorClass::Unarmored, Fx::ONE) });
        return None;
    };
    let foe = s.roster.men[j];
    let theirs = s.tempers.get(foe.band).copied().flatten();
    let ours = s.tempers.get(m.band).copied().flatten();
    let square = theirs.is_some_and(|t| t.order.shape == Shape::Square);
    let roll = luck(m.id, world.resource::<Tick>().0, 3) % 100;
    let mut much = combat::height_edge(map.ground(m.body.pos) - map.ground(foe.body.pos)) * combat::luck_of(roll as i32);
    if !square {
        much *= facing_multiplier(foe.body.heading, foe.body.pos, m.body.pos);
    }
    let fences = foe.company != 0 && !matches!(company_def(foe.soldier.kind).role, Role::Engine | Role::Hull);
    let fenced = fences && foe.soldier.down == 0 && (square || is_frontal(foe.body.heading, foe.body.pos, m.body.pos));
    if arms_of(&foe).mounted
        && m.company != 0
        && company_def(m.soldier.kind).braces
        && ours.is_some_and(|t| t.steady)
        && is_frontal(m.body.heading, m.body.pos, foe.body.pos)
    {
        much *= if arms.damage == DamageType::Pierce { combat::SPEARS_KEEP_OFF } else { combat::SHIELDS_KEEP_OFF };
    }

    if theirs.is_some_and(|t| t.braced && faces(&t, foe.body.pos, m.body.pos)) {
        much *= combat::WARDED;
    }

    let wedge = ours.is_some_and(|t| t.order.shape == Shape::Wedge);
    let charge = if arms.mounted { arms.charge } else if wedge { combat::WEDGE_BLOW } else { Fx::ONE };
    let riding = ours.is_some_and(|t| t.charges) && charge > Fx::ONE && m.soldier.run >= combat::RUN_UP;
    let mut ridden = false;
    if riding {
        m.soldier.run = Fx::ZERO;
        let spears = company_def(foe.soldier.kind).braces && foe.company != 0;
        let met = theirs.is_some_and(|t| faces(&t, foe.body.pos, m.body.pos));
        if met && theirs.is_some_and(|t| t.braced) {
            if arms.mounted {
                let theirs = arms_of(&foe);
                let hurt = blow(theirs.attack, theirs.damage, arms.armor, if spears { combat::SPEAR_BLOW } else { Fx::ONE });
                wounds.push(Wound { to: m.id, by: foe.company, hurt });
                world.resource_mut::<Shocks>().on(m.company).ridden = true;
            }
        } else if met && spears && theirs.is_some_and(|t| t.steady) {
            much *= Fx::ONE + (charge - Fx::ONE) / 2;
            ridden = true;
        } else {
            much *= charge;
            ridden = true;
        }
    }
    if fenced && !riding {
        let through = if arms_of(&foe).missile { combat::PAST_A_KNIFE } else { combat::GETS_THROUGH };
        if (luck(m.id, world.resource::<Tick>().0, 5) % 100) as i32 >= through {
            felt(world, s, m.band, &foe, false);
            return None;
        }
    }
    let hurt = blow(attack, kind, arms_of(&foe).armor, much);
    wounds.push(Wound { to: foe.id, by, hurt });
    if ridden && wedge && foe.company != 0 {
        // A wedge drives through to the man behind.
        let beyond = foe.body.pos.add(saladin_sim::steer::unit(foe.body.pos.sub(m.body.pos)));
        let next = s.roster.bands[foe.band].men().filter(|&k| k != j);
        if let Some(k) = next.min_by_key(|&k| (dist2(s.roster.men[k].body.pos, beyond), k))
            && dist2(s.roster.men[k].body.pos, beyond) < places(1, 1) * places(1, 1)
        {
            wounds.push(Wound { to: s.roster.men[k].id, by, hurt });
        }
    }
    felt(world, s, m.band, &foe, ridden);
    ridden.then_some(j)
}

/// The horse goes over a man on foot and carries him some way with it.
fn throw_down(world: &mut World, map: &Map, s: &mut Scratch, m: &Man, j: usize) {
    let foe = s.roster.men[j];
    if foe.company == 0 || foe.soldier.down > 0 || company_def(foe.soldier.kind).domain == Domain::Sea {
        return;
    }
    if !matches!(company_def(foe.soldier.kind).role, Role::Foot | Role::Missile) {
        return;
    }
    let way = saladin_sim::steer::unit(foe.body.pos.sub(m.body.pos));
    let to = foe.body.pos.add(way.scale(combat::THROWN_BACK));
    let level = foe.body.layer == Layer::Ground;
    if level && map.segment_clear(Domain::Land, foe.body.pos, to) && face_to_face(world, map, &foe, to, Layer::Ground)
        && world.resource::<Works>().may_stand(foe.team, Tile::under(to), Layer::Ground, false)
        && let Some(mut b) = world.get_mut::<Body>(foe.entity)
    {
        b.pos = to;
        s.roster.men[j].body.pos = to;
    }
    if let Some(mut soldier) = world.get_mut::<Soldier>(foe.entity) {
        soldier.down = combat::THROWN;
        s.roster.men[j].soldier.down = combat::THROWN;
    }
    world.resource_mut::<Chronicle>().0.push(Event::Thrown { soldier: foe.id, by: m.company, at: foe.body.pos });
}

/// Note on the struck man's company from which side it came.
fn felt(world: &mut World, s: &Scratch, from: usize, foe: &Man, ridden: bool) {
    let (Some(theirs), true) = (s.tempers.get(foe.band).copied().flatten(), foe.company != 0) else { return };
    if company_def(foe.soldier.kind).role == Role::Hull {
        return;
    }
    let mut shocks = world.resource_mut::<Shocks>();
    let shock = shocks.on(foe.company);
    shock.struck = true;
    shock.ridden |= ridden;
    if let (Some(from), own) = (s.roster.bands.get(from), &s.roster.bands[foe.band])
        && !faces(&theirs, own.middle, from.middle)
    {
        shock.rear |= is_rear(theirs.heading, own.middle, from.middle);
        shock.flank = true;
    }
}

/// A number nobody can foresee and every machine agrees on.
fn luck(man: u64, tick: u64, salt: u32) -> u32 {
    hash2_u32(tick as i32, man as i32, salt)
}

/// An arrow, a bolt or a stone.
fn loose(world: &mut World, map: &Map, s: &Scratch, m: &Man, arms: &Arms, steady: bool, wounds: &mut Vec<Wound>) {
    let tick = world.resource::<Tick>().0;
    let mark = s.index.get(&m.soldier.target).map(|&j| s.roster.men[j]);
    let Some(at) = mark.map(|f| f.body.pos).or_else(|| {
        s.prey.binary_search_by_key(&m.soldier.target, |p| p.id).ok().map(|i| s.prey[i].at)
    }) else {
        return;
    };
    let engine = m.soldier.kind == CompanyKind::Mangonel;
    let burst = match m.soldier.kind {
        CompanyKind::Mangonel => places(3, 2),
        CompanyKind::Naffatun | CompanyKind::FireGalley => places(1, 1),
        _ => Fx::ZERO,
    };
    let by = m.company;
    world.resource_mut::<Chronicle>().0.push(Event::Shot { by, from: m.body.pos, to: at, engine });

    if m.company != 0 && company_def(m.soldier.kind).role == Role::Hull && burst == Fx::ZERO {
        volley(world, map, s, m, arms, (mark, at), wounds);
        return;
    }

    let luck = |salt: u32| (luck(m.id, tick, salt) % 100) as i32;
    let near = |j: &usize, reach: Fx| dist2(s.roster.men[*j].body.pos, at) <= reach * reach;
    let standing = s.roster.bands.iter().filter(|b| {
        let reach = b.spread + fx!("2");
        dist2(b.middle, at) <= reach * reach
    });
    // A shot at the foot of a wall does not find the men on top of it.
    let level = mark.map_or(Layer::Ground, |f| f.body.layer);
    if burst > Fx::ZERO {
        for b in standing {
            for j in b.men().filter(|j| near(j, burst) && s.roster.men[*j].body.layer == level) {
                let foe = &s.roster.men[j];
                let much = if near(&j, places(1, 2)) { Fx::ONE } else { fx!("0.6") };
                wounds.push(Wound { to: foe.id, by, hurt: blow(arms.attack, if engine { DamageType::Blunt } else { arms.damage }, arms_of(foe).armor, much) });
                // Fire shakes men as a charge does.
                felt(world, s, m.band, foe, !engine);
            }
        }
        return;
    }

    let (mut friends, mut foes) = (0, 0);
    let mut friend = None;
    for b in standing {
        for j in b.men().filter(|j| near(j, places(1, 1)) && s.roster.men[*j].body.layer == level) {
            if s.roster.men[j].team == m.team {
                friends += 1;
                friend = friend.min(Some(j)).or(Some(j));
            } else {
                foes += 1;
            }
        }
    }
    let moving = mark.is_some_and(|f| s.tempers.get(f.band).copied().flatten().is_some_and(|t| !t.steady));
    let gap = dist(at, m.body.pos);
    let scattered = mark.is_some_and(|f| f.company != 0 && company_def(f.soldier.kind).skirmishes());
    if luck(1) >= combat::aim(gap, arms.range, moving) - if scattered { combat::SCATTERED } else { 0 } {
        return;
    }
    let strays = luck(2) < combat::stray(friends, foes);
    let struck = if strays { friend.map(|j| s.roster.men[j]) } else { mark };
    let Some(foe) = struck else {
        wounds.push(Wound { to: m.soldier.target, by, hurt: blow(arms.attack, arms.damage, ArmorClass::Unarmored, Fx::ONE) });
        return;
    };

    let theirs = s.tempers.get(foe.band).copied().flatten();
    let ours = s.tempers.get(m.band).copied().flatten();
    let square = theirs.is_some_and(|t| t.order.shape == Shape::Square);
    let front = is_frontal(foe.body.heading, foe.body.pos, m.body.pos);
    let mut much = combat::height_edge(map.ground(m.body.pos) - map.ground(foe.body.pos));
    if !square {
        much *= facing_multiplier(foe.body.heading, foe.body.pos, m.body.pos);
    }
    if front && theirs.is_some_and(|t| t.braced) {
        much *= combat::SHIELDED;
    }
    if ours.is_some_and(|t| matches!(t.order.shape, Shape::Wedge | Shape::Square)) {
        much /= 2;
    }
    if !steady {
        much *= combat::FROM_THE_SADDLE;
    }
    if arms.flat && m.body.layer == Layer::Ground && over_friends(s, m, at) {
        much *= combat::LOBBED;
    }
    much *= cover(world, &foe, m);
    wounds.push(Wound { to: foe.id, by, hurt: blow(arms.attack, arms.damage, arms_of(&foe).armor, much) });
    if !strays && foe.company != 0 {
        // Arrows from the side hurt more, but only men who come from there turn
        // a flank.
        world.resource_mut::<Shocks>().on(foe.company).struck = true;
    }
}

/// Bows a ship's deck looses at once, and how far round the mark they fall.
const DECK: u32 = 6;
const SPREAD: Fx = places(5, 2);

/// A deck full of bowmen shoots at everybody round the mark. Against another ship
/// they do little to her timbers and more to whoever she carries.
fn volley(world: &mut World, map: &Map, s: &Scratch, m: &Man, arms: &Arms, (mark, at): (Option<Man>, V2), wounds: &mut Vec<Wound>) {
    let tick = world.resource::<Tick>().0;
    let by = m.company;
    let aim = combat::aim(dist(at, m.body.pos), arms.range, false);
    let hits = |n: u32| (luck(m.id, tick, 20 + n) % 100) as i32 <= aim;
    let wound = |to: u64, armor: ArmorClass, much: Fx| Wound { to, by, hurt: blow(arms.attack, arms.damage, armor, much) };
    let Some(mark) = mark else {
        wounds.extend((0..2).filter(|&n| hits(n)).map(|_| wound(m.soldier.target, ArmorClass::Unarmored, Fx::ONE)));
        return;
    };
    let ship = mark.company != 0 && company_def(mark.soldier.kind).role == Role::Hull;
    if ship {
        wounds.push(wound(mark.id, arms_of(&mark).armor, Fx::from_num(DECK)));
        let mut deck: Vec<(u64, ArmorClass)> = world
            .query::<(&GameId, &Housed, &Soldier)>()
            .iter(world)
            .filter(|(_, h, _)| h.host == mark.company)
            .map(|(id, _, c)| (id.0, company_def(c.kind).armor))
            .collect();
        deck.sort_unstable_by_key(|d| d.0);
        if !deck.is_empty() && hits(0) {
            let (to, armor) = deck[(luck(m.id, tick, 19) as usize) % deck.len()];
            wounds.push(wound(to, armor, Fx::ONE));
        }
        return;
    }
    let near: Vec<usize> = s
        .roster
        .bands
        .iter()
        .filter(|b| b.team != m.team && dist(b.middle, at) <= b.spread + SPREAD)
        .flat_map(|b| b.men())
        .filter(|&j| s.roster.men[j].body.layer == mark.body.layer && dist2(s.roster.men[j].body.pos, at) <= SPREAD * SPREAD)
        .collect();
    for n in (0..DECK).filter(|&n| hits(n)) {
        let foe = if near.is_empty() { mark } else { s.roster.men[near[(luck(m.id, tick, 30 + n) as usize) % near.len()]] };
        let lift = combat::height_edge(height(map, m) - height(map, &foe));
        wounds.push(wound(foe.id, arms_of(&foe).armor, lift * cover(world, &foe, m)));
        if foe.company != 0 {
            world.resource_mut::<Shocks>().on(foe.company).struck = true;
        }
    }
}

/// What the stones, the lie of the wall or a roof over the digging leave of a shot.
fn cover(world: &World, foe: &Man, from: &Man) -> Fx {
    let stones = world
        .resource::<Works>()
        .cover((from.body.pos, from.body.layer), (foe.body.pos, foe.body.layer));
    Fx::ONE - stones.max(super::shelter(world, foe.company, from.body.layer))
}

/// Whether another company of his own side stands in a man's line of fire.
fn over_friends(s: &Scratch, m: &Man, at: V2) -> bool {
    let way = at.sub(m.body.pos);
    let len = way.len();
    if len <= Fx::ZERO {
        return false;
    }
    let dir = V2::new(way.x / len, way.y / len);
    s.roster.bands.iter().filter(|b| b.team == m.team && b.id != m.company).any(|b| {
        let off = b.middle.sub(m.body.pos);
        let ahead = off.x * dir.x + off.y * dir.y;
        if ahead < -b.spread || ahead > len + b.spread {
            return false;
        }
        b.men().any(|j| {
            let off = s.roster.men[j].body.pos.sub(m.body.pos);
            let (ahead, aside) = (off.x * dir.x + off.y * dir.y, (off.x * dir.y - off.y * dir.x).abs());
            ahead > places(1, 2) && ahead < len - places(4, 5) && aside < places(1, 2)
        })
    })
}

/// Take the wounds off, bury the dead and close the ranks.
fn deal_out(world: &mut World, s: &Scratch, wounds: &mut Vec<Wound>) {
    // Stakes and falls take a man's life where he stands; he is buried here too.
    let mut people = world.query_filtered::<(&GameId, &Health), Without<Building>>();
    let from = wounds.len();
    wounds.extend(people.iter(world).filter(|(_, h)| h.hp <= 0).map(|(id, _)| Wound { to: id.0, by: 0, hurt: 0 }));
    wounds[from..].sort_unstable_by_key(|w| w.to);

    let mut thinned: Vec<u64> = Vec::new();
    let mut n = 0;
    while n < wounds.len() {
        let w = wounds[n];
        n += 1;
        let Some(e) = entity(world, w.to) else { continue };
        if world.get::<Commander>(e).is_some_and(|c| c.fate != Fate::Free) {
            continue;
        }
        let Some(mut health) = world.get_mut::<Health>(e) else { continue };
        health.hp -= w.hurt;
        if health.hp > 0 {
            continue;
        }
        let at = world.get::<Body>(e).map_or(V2::ZERO, |b| b.pos);
        if world.get::<Commander>(e).is_some() {
            let by = get::<Owner>(world, w.by).map_or(0, |o| o.0);
            let team = take_captive(world, e, by);
            world.resource_mut::<Shocks>().leaders.push((team, at));
            continue;
        }
        let owner = world.get::<Owner>(e).map_or(0, |o| o.0);
        let slayer = get::<Owner>(world, w.by).map_or(0, |o| o.0);
        if let Some(mut t) = get_mut::<Tally>(world, slayer)
            && slayer != owner
        {
            t.slain += 1;
        }
        if let Some(mut c) = get_mut::<Company>(world, w.by) {
            c.kills = c.kills.saturating_add(1);
            c.honours = HONOURS_AT.iter().filter(|&&n| c.kills >= n).count() as u8;
        }
        if let Some(&Member(company)) = world.get::<Member>(e) {
            if let Some(mut t) = get_mut::<Tally>(world, owner) {
                t.lost += 1;
            }
            world.resource_mut::<Shocks>().on(company).dead += 1;
            world.resource_mut::<Chronicle>().0.push(Event::Fell { soldier: w.to, company, at });
            thinned.push(company);
            despawn(world, w.to);
            if commands::men_of(world, company).is_empty() {
                // Whoever was aboard goes down with the hull.
                let mut aboard = world.query::<(&GameId, &Housed)>();
                let mut lost: Vec<u64> = aboard.iter(world).filter(|(_, h)| h.host == company).map(|(id, _)| id.0).collect();
                lost.sort_unstable();
                wounds.extend(lost.into_iter().map(|to| Wound { to, by: w.by, hurt: i32::MAX / 2 }));
                despawn(world, company);
            }
        } else {
            despawn(world, w.to);
        }
    }
    thinned.sort_unstable();
    thinned.dedup();
    for company in thinned {
        let files = s
            .roster
            .bands
            .iter()
            .position(|b| b.id == company)
            .and_then(|b| s.tempers[b])
            .map_or(1, |t| t.files);
        close_ranks(world, company, files);
    }
}

/// Give the men who are left, and not indoors, the places in order.
pub(super) fn close_ranks(world: &mut World, company: u64, files: u8) {
    let mut men = commands::men_of(world, company);
    men.retain(|m| world.get::<Housed>(m.1).is_none());
    let mut slots: Vec<u8> = men.iter().filter_map(|m| world.get::<Soldier>(m.1)).map(|s| s.slot).collect();
    battle_line::close_up(&mut slots, files);
    for ((_, e), slot) in men.into_iter().zip(slots) {
        if let Some(mut soldier) = world.get_mut::<Soldier>(e) {
            soldier.slot = slot;
        }
    }
}

/// How long a captive waits when nobody pays.
pub(super) const CAPTIVITY: u64 = 180 * TICKS_PER_SECOND;

/// Take a commander prisoner for a player. Returns the team that lost him.
pub(super) fn take_captive(world: &mut World, e: Entity, by: u64) -> u8 {
    let tick = world.resource::<Tick>().0;
    let player = world.get::<Owner>(e).map_or(0, |o| o.0);
    if let Some(mut c) = world.get_mut::<Commander>(e) {
        *c = Commander { with: 0, fate: Fate::Captive { until: tick + CAPTIVITY }, goal: None };
    }
    if let Some(mut t) = get_mut::<Tally>(world, player) {
        t.captured += 1;
    }
    world.resource_mut::<Chronicle>().0.push(Event::CommanderDown { player, by });
    get::<Realm>(world, player).map_or(works::NEUTRAL, |r| r.team)
}
