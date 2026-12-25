//! How strong places change hands: engines, axes, galleries, ladders and fire
//! against the pieces, bows from inside them, and hunger with terms at the end.
//!
//! Men fighting men belongs to `fight`. An engine shoots here only at a piece it
//! was told to hit, or when no enemy man is in its reach.

use super::castle::{Band, CastleWork, Field, Man, clear, fall, gap2, hurt, within};
use super::council;
use super::fight::walled_off;
use crate::*;
use bevy_platform::collections::HashSet;
use saladin_sim::combat::blow;
use saladin_sim::fortress::{
    self, CREW, LADDER_SECS, STAIR_FOOT, STORMERS, Tool, Vantage, bite, burn_secs, door_secs, ladders_reach, sap_secs,
};
use saladin_sim::structures::{Footing, Pen, joins_walls};
use saladin_sim::{
    ArmorClass, Boon, BuildState, BuildingKind, CompanyKind, Domain, Fx, Layer, Order,
    Role, SiteKind, Task, Tile, company_def, dist, dist2, fx, fx_sqrt, strength_of,
};

/// Seconds between two runs of the besieger's work.
const BEAT: Fx = fx!("0.2");
/// How near a man must be to lay hands on a piece.
const HAND: Fx = fx!("1.3");
/// Men this near the mouth of a gallery take their turn in it.
const GALLERY: Fx = fx!("2.5");
/// Enemies on foot this near a gallery stop the digging where they can get at the
/// diggers. From behind the wall they dig to meet it: each of them undoes the
/// work of so much of a man.
const COUNTERMINE: Fx = fx!("2.5");
const COUNTERMINER: Fx = fx!("0.08");
/// Defenders this near a Keep, or inside it, each hold off one of those who
/// storm it.
const HALL: Fx = fx!("7.5");
/// Seconds of work at its doors after which the whole castle has heard it.
const LOUD: Fx = fx!("3");
/// Riders have no axes with them and leave men with the horses.
const DISMOUNTED: Fx = fx!("0.75");
/// Digging this long puts the crew under a roof of its own.
const ROOFED: Fx = fx!("2");
const ROOF: Fx = fx!("0.9");
/// Mantlets keep this much of what is shot down at men who stand before a wall.
/// On the move, or against another who stands on the ground, they have none.
const MANTLET: Fx = fx!("0.6");
/// Men who can carry and raise one ladder.
const RUNGS: Fx = fx!("4");
/// Seconds of raising one man on top undoes in a beat: he holds off a whole crew,
/// so the wall has to be shot clear before anybody climbs.
const PUSH: Fx = fx!("0.2");
const DITCH_SECS: Fx = fx!("6");
const MOAT_SECS: Fx = fx!("12");
const RUBBLE_SECS: Fx = fx!("8");
const FILL_REACH: Fx = fx!("3");
/// Stones splinter against masonry and take the heart out of whoever stands on it.
const SPLINTERS: i32 = 12;
const SPLINTER_NERVE: Fx = fx!("1.5");
const FALL_NERVE: Fx = fx!("10");
const SPLASH: Fx = fx!("1.2");
/// Beyond this an engine's stone strays to a neighbouring tile four times in ten.
const TRUE_SHOT: Fx = fx!("5");
const STRAY_PCT: u32 = 40;
/// Thrown fire takes hold in this many beats and burns so long.
const TORCH_BEATS: u64 = 20;
const TORCH_BURNS: u64 = 40 * TICKS_PER_SECOND;

const INVEST_REACH: Fx = fx!("14");
/// Ground this near an enemy company is no way out.
const BLOCKADE: Fx = fx!("10");
const LOOK_FOR_WAY_OUT: usize = 24_000;

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(
        (assault, invest.run_if(super::every(20)))
            .chain()
            .after(CastleWork)
            .before(SimSet::Fight)
            .run_if(super::running)
            .run_if(super::every(4)),
    );
}

fn assault(world: &mut World) {
    let field = world.remove_resource::<Field>().unwrap_or_default();
    let tick = world.resource::<Tick>().0;
    slacken(world);
    let mut gangs = Gangs::default();
    for band in field.bands.iter().filter(|b| !b.broken) {
        let role = company_def(band.kind).role;
        if role == Role::Engine {
            engine(world, &field, band, tick);
            continue;
        }
        match band.order.task {
            Task::Attack => hands(world, &field, band, tick, &mut gangs),
            Task::Occupy if matches!(role, Role::Foot | Role::Missile) => {
                raise_ladders(world, &field, band, &mut gangs)
            }
            Task::Fill if matches!(role, Role::Foot | Role::Missile) => {
                fill(world, &field, band, tick, &mut gangs)
            }
            _ => {}
        }
        if role == Role::Missile {
            volley(world, &field, band, tick);
        }
    }
    hold_ladders(world, &field);
    world.insert_resource(field);
}

/// Hands already at each piece this beat: there is room for one gang, however many
/// companies are sent.
#[derive(Default)]
struct Gangs(Vec<(u64, Fx)>);

impl Gangs {
    /// How many of `men` still find room, where so many can work.
    fn join(&mut self, piece: u64, men: Fx, room: Fx) -> Fx {
        match self.0.iter_mut().find(|g| g.0 == piece) {
            Some(g) => {
                let taken = men.min(room - g.1);
                g.1 += taken;
                taken
            }
            None => {
                self.0.push((piece, men.min(room)));
                men.min(room)
            }
        }
    }
}

/// A piece of another team's that still stands.
fn hostile_piece(world: &World, field: &Field, team: u8, id: u64) -> Option<Building> {
    let b = *get::<Building>(world, id)?;
    let owner = get::<Owner>(world, id)?.0;
    (b.standing() && saladin_sim::rules::hostile(field.team(owner), team)).then_some(b)
}

/// Damage a piece. The one door every blow, stone and flame goes through. True
/// when it brought the piece down.
pub(super) fn batter(world: &mut World, id: u64, damage: i32) -> bool {
    let (Some(e), Some(b)) = (entity(world, id), get::<Building>(world, id).copied()) else { return false };
    if matches!(b.state, BuildState::Rubble | BuildState::Blueprint) || damage <= 0 {
        return false;
    }
    let tick = world.resource::<Tick>().0;
    let Some(mut h) = world.get_mut::<Health>(e) else { return false };
    h.hp -= damage;
    let down = h.hp <= 0;
    if !down {
        world.entity_mut(e).insert(Struck(tick));
        return false;
    }
    fall(world, id);
    true
}

// Engines

fn engine(world: &mut World, field: &Field, band: &Band, tick: u64) {
    let def = company_def(band.kind);
    let ram = band.kind == CompanyKind::Ram;
    for m in field.of(band) {
        // Told by the clock, so no counter is shared with the fighting.
        if !(tick / 4 + m.id).is_multiple_of(u64::from(def.strike_ticks)) {
            continue;
        }
        let host = get::<Building>(world, m.host).copied();
        let from = host.map_or(m.pos, |b| b.centre());
        let lift = host.map_or_else(
            || world.resource::<Works>().vantage(m.tile(), m.layer),
            |b| fortress::vantage(b.kind, b.level),
        );
        let longer = council::longer_throw(world, band.owner, band.kind);
        let reach = def.range + if ram { Fx::ZERO } else { lift.range + longer };
        let Some((id, b)) = mark(world, field, band, m, from, reach, ram) else { continue };
        if ram {
            // There is room for one at a gate. A second takes over when it is lost.
            let other = |o: &&Man| o.kind == CompanyKind::Ram && o.team == band.team && o.host == 0;
            if field.near(b.centre(), def.range + b.girth()).filter(other).any(|o| o.id < m.id && within(&b, o.pos, def.range)) {
                continue;
            }
            let hit = blow(def.attack, def.damage, ArmorClass::Stone, bite(Tool::Ram, b.kind));
            shot(world, m.id, from, b.centre());
            if batter(world, id, hit) {
                press_on(world, field, id, &b);
            }
        } else {
            throw(world, field, band, m.id, from, (id, b), tick);
        }
    }
}

/// What an engine hits: the piece it was sent against or whatever stands between,
/// else anything near when there is no man to shoot at.
fn mark(
    world: &World,
    field: &Field,
    band: &Band,
    m: &Man,
    from: V2,
    reach: Fx,
    ram: bool,
) -> Option<(u64, Building)> {
    let works = world.resource::<Works>();
    let vision = world.resource::<Vision>();
    let sent = (band.order.task == Task::Attack)
        .then(|| hostile_piece(world, field, band.team, band.order.subject))
        .flatten();
    if let Some(b) = sent.filter(|b| within(b, from, reach)) {
        return Some((band.order.subject, b));
    }
    if !ram && band.order.task == Task::March {
        return None;
    }
    let busy = |e: &&Man| e.team != band.team && e.company != 0 && vision.spots(band.team, e.company);
    if !ram && sent.is_none() && field.near(from, reach).any(|e| busy(&e)) {
        return None;
    }
    let goal = sent.map_or(from, |b| b.centre());
    let r = reach.ceil().to_num::<i32>();
    let home = m.tile();
    (-r..=r)
        .flat_map(|y| (-r..=r).map(move |x| home.step(x, y)))
        .filter_map(|t| works.cell(t))
        .filter(|c| c.team != band.team && c.state == BuildState::Standing)
        .filter(|c| !matches!(saladin_sim::structure_def(c.kind).footing, Footing::Open | Footing::Trench))
        .filter_map(|c| Some((c.id, *get::<Building>(world, c.id)?)))
        .filter(|(_, b)| within(b, from, reach) && (ram || vision.sees(band.team, b.centre())))
        .min_by_key(|(id, b)| (dist2(b.centre(), goal), gap2(b, from), *id))
}

fn shot(world: &mut World, by: u64, from: V2, to: V2) {
    world.resource_mut::<Chronicle>().0.push(Event::Shot { by, from, to, engine: true });
}

/// A stone flies over whatever is lower than its mark, and not always straight.
fn throw(world: &mut World, field: &Field, band: &Band, by: u64, from: V2, aim: (u64, Building), tick: u64) {
    let (mut id, mut b) = aim;
    let mut to = b.tiles().min_by_key(|t| (dist2(t.centre(), from), *t)).map_or(b.centre(), Tile::centre);
    let steps = (dist(from, to) * 2).to_num::<i32>();
    for i in 1..steps {
        let p = from.add(to.sub(from).scale(Fx::from_num(i) / Fx::from_num(steps)));
        let t = Tile::under(p);
        let Some(c) = world.resource::<Works>().cell(t).copied() else { continue };
        let tall = fortress::height(c.kind, c.level);
        let stands = c.state == BuildState::Standing && c.team != band.team && tall > 0;
        if stands && c.id != id && tall >= fortress::height(b.kind, b.level) {
            let Some(between) = get::<Building>(world, c.id).copied() else { continue };
            (id, b, to) = (c.id, between, t.centre());
            break;
        }
    }
    let roll = saladin_sim::hash2_u32(by as i32, tick as i32, 0x57a7);
    if dist2(from, to) > TRUE_SHOT * TRUE_SHOT && roll % 100 < STRAY_PCT {
        let (dx, dy) = STAIR_FOOT[(roll / 100 % 4) as usize];
        let t = Tile::under(to).step(dx, dy);
        to = t.centre();
        let struck = world.resource::<Works>().cell(t).filter(|c| c.team != band.team).map(|c| c.id);
        match struck.and_then(|s| Some((s, hostile_piece(world, field, band.team, s)?))) {
            Some(hit) => (id, b) = hit,
            None => {
                shot(world, by, from, to);
                return;
            }
        }
    }
    shot(world, by, from, to);
    let def = company_def(CompanyKind::Mangonel);
    let hit = blow(def.attack, def.damage, ArmorClass::Stone, bite(Tool::Stone, b.kind));
    let on_top: Vec<(u64, u64)> = field
        .near(to, SPLASH)
        .filter(|m| m.host == 0 && m.layer == Layer::Walkway && m.team != band.team)
        .map(|m| (m.company, m.id))
        .collect();
    let fell = batter(world, id, hit);
    let mut shaken: Vec<u64> = on_top.iter().map(|m| m.0).collect();
    for (_, man) in on_top {
        hurt(world, man, band.id, SPLINTERS);
    }
    shaken.sort_unstable();
    shaken.dedup();
    for company in shaken {
        if let Some(mut n) = get_mut::<Nerve>(world, company) {
            n.now = (n.now - if fell { FALL_NERVE } else { SPLINTER_NERVE }).max(Fx::ZERO);
            n.last_blow = tick;
        }
    }
    if fell {
        press_on(world, field, id, &b);
    }
}

/// When a piece falls, whoever was sent against it goes on to what stands behind,
/// so a thick wall is one order and not three. With nothing behind, they stand.
fn press_on(world: &mut World, field: &Field, fallen: u64, b: &Building) {
    let tick = world.resource::<Tick>().0;
    for band in field.bands.iter().filter(|c| c.order.task == Task::Attack && c.order.subject == fallen) {
        let way = b.centre().sub(band.anchor);
        let (sx, sy) = if way.x.abs() >= way.y.abs() {
            (way.x.signum().to_num::<i32>(), 0)
        } else {
            (0, way.y.signum().to_num::<i32>())
        };
        let works = world.resource::<Works>();
        let behind = b
            .tiles()
            .map(|t| t.step(sx, sy))
            .filter_map(|t| works.cell(t))
            .find(|c| {
                c.id != fallen
                    && c.team != band.team
                    && c.state == BuildState::Standing
                    && fortress::height(c.kind, c.level) > 0
            })
            .map(|c| c.id);
        let Some(mut orders) = world.get_mut::<Orders>(band.entity) else { continue };
        if orders.now.subject != fallen {
            continue;
        }
        orders.now = match behind {
            Some(next) => Order { subject: next, issued: tick, ..orders.now },
            None => Order { task: Task::Hold, subject: 0, at: band.anchor, issued: tick, ..orders.now },
        };
    }
}

// Hands

/// Men sent against a piece: axes on timber, picks under stone, fire on whatever
/// burns.
fn hands(world: &mut World, field: &Field, band: &Band, tick: u64, gangs: &mut Gangs) {
    let id = band.order.subject;
    let Some(b) = hostile_piece(world, field, band.team, id) else { return };
    let def = company_def(band.kind);
    let beat = tick / 4;
    let afoot = |m: &&Man| m.host == 0 && m.layer == Layer::Ground;
    if matches!(band.kind, CompanyKind::Naffatun | CompanyKind::FireGalley) {
        let throw = def.range + council::longer_throw(world, band.owner, band.kind);
        let crew = field.of(band).iter().filter(afoot).filter(|m| within(&b, m.pos, throw)).count();
        if crew >= usize::from(def.men.min(3))
            && burn_secs(b.kind).is_some()
            && (beat + band.id).is_multiple_of(TORCH_BEATS)
            && let Some(e) = entity(world, id)
        {
            world.entity_mut(e).insert(Burning { until: tick + TORCH_BURNS });
        }
        return;
    }
    if matches!(def.role, Role::Missile | Role::Hull) || (def.role == Role::Horse && joins_walls(b.kind)) {
        return;
    }
    if b.kind == BuildingKind::Keep {
        storm(world, field, band, &b, gangs);
        return;
    }
    let near = |reach: Fx| field.of(band).iter().filter(afoot).filter(move |m| within(&b, m.pos, reach));
    let share = bite(Tool::Axe, b.kind);
    if share > Fx::ZERO {
        let blows =
            near(HAND).filter(|m| (beat + m.id).is_multiple_of(u64::from(def.strike_ticks))).count() as i32;
        let hit = blow(def.attack, def.damage, ArmorClass::Stone, share);
        if blows > 0 && batter(world, id, hit * blows) {
            press_on(world, field, id, &b);
        }
        return;
    }
    let Some(secs) = sap_secs(b.kind, b.level).filter(|_| def.role == Role::Foot) else { return };
    let crew: Fx = near(GALLERY).map(|m| effort(world, m)).sum::<Fx>();
    let foes = || {
        let near = field.near(b.centre(), COUNTERMINE + b.girth()).filter(|m| within(&b, m.pos, COUNTERMINE));
        near.filter(|m| m.team != band.team && m.company != 0 && m.host == 0 && m.layer == Layer::Ground)
    };
    let met = foes().any(|m| !walled_off(world, m.team, m.pos, band.anchor));
    let within = (foes().count() as i64).min(CREW);
    let works = world.resource::<Works>();
    // Water finds its way into any digging beside it.
    let drowned = saladin_sim::placement::border(b.kind, b.at, b.facing)
        .into_iter()
        .any(|t| works.cell(t).is_some_and(|c| c.flooded));
    if crew < 2 || met || drowned {
        return;
    }
    let first = gangs.0.iter().all(|g| g.0 != id);
    let crew = gangs.join(id, crew, Fx::from_num(CREW));
    let sappers = council::holds(world, band.owner, Boon::Sappers);
    let secs = if sappers { secs * 2 / 3 } else { secs };
    let Some(e) = entity(world, id) else { return };
    let old = world.get::<Mine>(e).copied().filter(|m| field.team(m.by) == band.team);
    let so_far = old.map_or(Fx::ZERO, |m| m.done);
    // What the timbers slacken by in a beat is added back.
    let done = so_far + BEAT * crew / CREW / (Fx::ONE + COUNTERMINER * within) + if first { SLACK } else { Fx::ZERO };
    if done < secs {
        let told = old.is_some_and(|m| m.told);
        if done >= LOUD && !told {
            world.resource_mut::<Chronicle>().0.push(Event::Undermined { building: id, by: band.owner });
        }
        let nearest = |t: &Tile| (dist2(t.centre(), band.anchor), *t);
        let mouth = old.map(|m| m.mouth).or_else(|| saladin_sim::placement::border(b.kind, b.at, b.facing).into_iter().min_by_key(nearest));
        let Some(e) = entity(world, id) else { return };
        world.entity_mut(e).insert(Mine { by: band.owner, mouth: mouth.unwrap_or(b.at), done, told: told || done >= LOUD });
        return;
    }
    let beside: Vec<u64> = if sappers { neighbours(world, &b, id) } else { Vec::new() };
    fall(world, id);
    for n in beside {
        fall(world, n);
    }
    press_on(world, field, id, &b);
}

/// Men at the doors of a Keep. Whoever stands against them there undoes their
/// work man for man, so a Keep falls to those who have beaten its defenders and
/// to nobody else.
fn storm(world: &mut World, field: &Field, band: &Band, b: &Building, gangs: &mut Gangs) {
    let id = band.order.subject;
    let hands = field.of(band).iter().filter(|m| m.host == 0 && m.layer == Layer::Ground && within(b, m.pos, GALLERY));
    let share = if company_def(band.kind).role == Role::Horse { DISMOUNTED } else { Fx::ONE };
    let hands = Fx::from_num(hands.count() as i64) * share;
    let Some(e) = entity(world, id).filter(|_| hands > Fx::ZERO) else { return };
    let owner = world.get::<Owner>(e).map_or(0, |o| o.0);
    let first = gangs.0.iter().all(|g| g.0 != id);
    let room = Fx::from_num(STORMERS);
    let hands = gangs.join(id, hands, room);
    let held = || {
        let team = field.team(owner);
        let stands = |m: &&Man| m.host == id || m.host == 0 && within(b, m.pos, HALL);
        let fit = field.bands.iter().filter(move |d| d.team == team && !d.broken);
        Fx::from_num(fit.flat_map(|d| field.of(d)).filter(stands).count() as i64)
    };
    let against = if first { held().min(room) } else { Fx::ZERO };
    let old = world.get::<Mine>(e).copied().filter(|m| field.team(m.by) == band.team);
    let kept = if first { SLACK } else { Fx::ZERO };
    let done = old.map_or(Fx::ZERO, |m| m.done) + BEAT * (hands - against) / STORMERS + kept;
    if done <= Fx::ZERO {
        world.entity_mut(e).remove::<Mine>();
        return;
    }
    if done < door_secs(b.level) {
        let told = old.is_some_and(|m| m.told);
        if done >= LOUD && !told {
            world.resource_mut::<Chronicle>().0.push(Event::DoorsTried { place: id, by: band.owner });
        }
        world.entity_mut(e).insert(Mine { by: band.owner, mouth: b.at, done, told: told || done >= LOUD });
        return;
    }
    world.entity_mut(e).remove::<Mine>();
    let mut within: Vec<(u64, Entity)> = world
        .query::<(&GameId, Entity, &Owner, &Commander, &Body)>()
        .iter(world)
        .filter(|(_, _, o, c, b)| c.fate == Fate::Free && super::roster::within_keep(world, o.0, c, b) == Some(id))
        .map(|(lord, e, ..)| (lord.0, e))
        .collect();
    within.sort_unstable();
    for (_, lord) in within {
        super::fight::take_captive(world, lord, band.owner);
    }
    let place = Place { id, owner, team: field.team(owner), at: b.centre(), reach: INVEST_REACH };
    let place = places(world, field).into_iter().find(|p| p.id == id).unwrap_or(place);
    surrender(world, field, &place, band.owner);
    world.resource_mut::<Chronicle>().0.push(Event::Stormed { place: id, from: owner, by: band.owner });
}

/// A man up to his waist in a ditch does half the work.
fn effort(world: &World, m: &Man) -> Fx {
    let ditch = world.resource::<Works>().cell(m.tile()).is_some_and(|c| c.kind == BuildingKind::Ditch);
    if ditch { fx!("0.5") } else { Fx::ONE }
}

/// The wall on either side of a piece, two tiles of it.
fn neighbours(world: &World, b: &Building, id: u64) -> Vec<u64> {
    let works = world.resource::<Works>();
    let mut out: Vec<u64> = saladin_sim::placement::border(b.kind, b.at, b.facing)
        .into_iter()
        .filter_map(|t| works.cell(t))
        .filter(|c| c.id != id && c.kind == BuildingKind::Wall && c.state == BuildState::Standing)
        .map(|c| c.id)
        .collect();
    out.sort_unstable();
    out.dedup();
    out.truncate(2);
    out
}

/// Seconds of work an untended gallery loses in a beat.
const SLACK: Fx = fx!("0.05");

fn slacken(world: &mut World) {
    let mut gone: Vec<Entity> = Vec::new();
    for (e, mut m) in world.query::<(Entity, &mut Mine)>().iter_mut(world) {
        m.done -= SLACK;
        if m.done <= Fx::ZERO {
            gone.push(e);
        }
    }
    for e in gone {
        world.entity_mut(e).remove::<Mine>();
    }
}

/// Share of missile damage a company is spared by what it has put up against it:
/// mantlets where it stands under a wall, and a roof over its gallery.
pub fn shelter(world: &World, company: u64, from: Layer) -> Fx {
    let stands = get::<Route>(world, company).is_some_and(|r| r.arrived && r.layer == Layer::Ground);
    let foot = get::<Company>(world, company).is_some_and(|c| company_def(c.kind).role != Role::Horse);
    let now = get::<Orders>(world, company).map(|o| o.now);
    // Hands that carry a ladder carry no mantlet.
    let carries = now.is_some_and(|o| o.task == Task::Occupy);
    let mantlet = if from == Layer::Walkway && stands && foot && !carries { MANTLET } else { Fx::ZERO };
    let Some(o) = now.filter(|o| o.task == Task::Attack) else { return mantlet };
    let ours = get::<Owner>(world, company).map(|o| o.0);
    let deep = get::<Mine>(world, o.subject).is_some_and(|m| Some(m.by) == ours && m.done >= ROOFED);
    if deep { ROOF } else { mantlet }
}

// Ladders and ditches

/// Up to three ladders, one for every four men, on the stretch they were sent to.
fn raise_ladders(world: &mut World, field: &Field, band: &Band, gangs: &mut Gangs) {
    let Some(b) = hostile_piece(world, field, band.team, band.order.subject) else { return };
    let works = world.resource::<Works>();
    let men = field.of(band);
    let mut stretch: Vec<(Fx, u64, Tile)> = (-2..=2)
        .flat_map(|y| (-2..=2).map(move |x| b.at.step(x, y)))
        .filter_map(|t| Some((t, works.cell(t)?)))
        .filter(|(_, c)| {
            c.team != band.team && c.state == BuildState::Standing && ladders_reach(c.kind, c.level)
        })
        .map(|(t, c)| (dist2(t.centre(), b.centre()), c.id, t))
        .collect();
    stretch.sort_unstable_by_key(|s| (s.0, s.1));
    let mut ready = Vec::new();
    for (_, id, wall) in stretch {
        if ready.len() >= (men.len() / 4).clamp(1, 3) {
            break;
        }
        if get::<Ladder>(world, id).is_some_and(|l| field.team(l.by) != band.team) {
            continue;
        }
        let map = world.resource::<Map>();
        let foot = get::<Ladder>(world, id).map(|l| l.foot).or_else(|| {
            STAIR_FOOT
                .map(|(x, y)| wall.step(x, y))
                .into_iter()
                .filter(|&t| {
                    map.point_clear(Domain::Land, t.centre())
                        && works.may_stand(band.team, t, Layer::Ground, false)
                })
                .min_by_key(|t| (dist2(t.centre(), band.anchor), *t))
        });
        let Some(foot) = foot else { continue };
        let reach = fx!("1.8") * fx!("1.8");
        let crew: Fx = men
            .iter()
            .filter(|m| m.host == 0 && m.layer == Layer::Ground && dist2(m.pos, foot.centre()) <= reach)
            .map(|m| effort(world, m))
            .sum();
        if crew >= Fx::ONE {
            ready.push((id, foot, crew.min(RUNGS)));
        }
    }
    for (id, foot, crew) in ready {
        let Some(e) = entity(world, id) else { continue };
        if world.get::<Ladder>(e).is_none() {
            world.entity_mut(e).insert(Ladder { by: band.owner, foot, done: Fx::ZERO, up: false });
        }
        if let Some(mut l) = world.get_mut::<Ladder>(e).filter(|l| l.done < LADDER_SECS) {
            // Read past change detection: only a ladder that is up changes the ground.
            l.bypass_change_detection().done += BEAT * gangs.join(id, crew, RUNGS) / RUNGS;
        }
    }
}

/// Men on top push ladders away until somebody climbs up to stop them.
fn hold_ladders(world: &mut World, field: &Field) {
    let mut all = world.query::<(Entity, &GameId, &Building, &Owner, &Ladder)>();
    let mut rows: Vec<(u64, Entity, V2, u64, Ladder)> =
        all.iter(world).map(|(e, id, b, o, l)| (id.0, e, b.centre(), o.0, *l)).collect();
    rows.sort_unstable_by_key(|r| r.0);
    for (_, e, top, owner, mut l) in rows {
        let (by, own) = (field.team(l.by), field.team(owner));
        let above = |m: &&Man| m.host == 0 && m.layer == Layer::Walkway;
        let pushing = field.near(top, fx!("0.9")).filter(above).filter(|m| m.team == own).count() as i64;
        let landed = field.near(top, fx!("1.5")).filter(above).any(|m| m.team == by);
        let climbing = field.near(l.foot.centre(), fx!("4")).any(|m| m.team == by);
        if pushing > 0 && !landed {
            l.done -= PUSH * pushing;
        } else if !climbing && !landed {
            l.done -= BEAT;
        }
        let up = l.done >= if l.up { LADDER_SECS / 2 } else { LADDER_SECS };
        if l.done < Fx::ZERO || (l.up && !up) {
            world.entity_mut(e).remove::<Ladder>();
        } else if up != l.up {
            world.entity_mut(e).insert(Ladder { up, ..l });
        } else if let Some(mut now) = world.get_mut::<Ladder>(e) {
            now.bypass_change_detection().done = l.done;
        }
    }
}

fn fill(world: &mut World, field: &Field, band: &Band, tick: u64, gangs: &mut Gangs) {
    let works = world.resource::<Works>();
    let at = Tile::under(band.order.at);
    let r = FILL_REACH.to_num::<i32>();
    let mut any = false;
    let mut best: Option<(Fx, Tile, u64, Fx, Fx)> = None;
    for t in (-r..=r).flat_map(|y| (-r..=r).map(move |x| at.step(x, y))) {
        let Some(c) = works.cell(t) else { continue };
        let secs = match (c.kind, c.state) {
            (_, BuildState::Rubble) => {
                RUBBLE_SECS * saladin_sim::placement::covered(c.kind, t, 0).count() as i64
            }
            (BuildingKind::Ditch, BuildState::Standing) if c.flooded => MOAT_SECS,
            (BuildingKind::Ditch, BuildState::Standing) => DITCH_SECS,
            _ => continue,
        };
        any = true;
        let reach = fx!("1.9") * fx!("1.9");
        let crew = field
            .of(band)
            .iter()
            .filter(|m| m.host == 0 && m.layer == Layer::Ground && dist2(m.pos, t.centre()) <= reach)
            .count() as i64;
        let row = (dist2(t.centre(), band.order.at), t, c.id, secs, Fx::from_num(crew));
        if crew >= 2 && best.is_none_or(|b| (row.0, row.1) < (b.0, b.1)) {
            best = Some(row);
        }
    }
    if !any {
        if let Some(mut o) = world.get_mut::<Orders>(band.entity) {
            o.now = Order { task: Task::Hold, subject: 0, issued: tick, ..o.now };
        }
        return;
    }
    let Some((_, _, id, secs, crew)) = best else { return };
    let Some(e) = entity(world, id) else { return };
    let done = world.get::<Filling>(e).map_or(Fx::ZERO, |f| f.0) + BEAT * gangs.join(id, crew, Fx::from_num(CREW)) / CREW;
    if done >= secs {
        clear(world, id);
    } else {
        world.entity_mut(e).insert(Filling(done));
    }
}

// Bows inside

/// Missile troops inside a tower or keep shoot from its height at whoever their
/// side can see.
fn volley(world: &mut World, field: &Field, band: &Band, tick: u64) {
    let def = company_def(band.kind);
    for m in field.of(band).iter().filter(|m| m.host != 0) {
        if !(tick / 4 + m.id).is_multiple_of(u64::from(def.strike_ticks)) {
            continue;
        }
        // Nobody draws a bow under the ground.
        let Some(b) = get::<Building>(world, m.host).copied().filter(|b| b.kind != BuildingKind::Postern) else { continue };
        let (from, reach) = (b.centre(), def.range + b.def().height_range);
        let vision = world.resource::<Vision>();
        let target = field
            .near(from, reach)
            .filter(|e| e.team != band.team && e.host == 0 && vision.spots(band.team, e.name()))
            .min_by_key(|e| (dist2(e.pos, from), e.id));
        let Some(t) = target else { continue };
        let cover = cover_of(world, t);
        let hit = blow(def.attack, def.damage, armour(t), Fx::ONE - cover);
        world.resource_mut::<Chronicle>().0.push(Event::Shot { by: m.id, from, to: t.pos, engine: false });
        hurt(world, t.id, band.id, hit);
        if let Some(mut n) = get_mut::<Nerve>(world, t.company) {
            n.last_blow = tick;
        }
    }
}

fn armour(m: &Man) -> ArmorClass {
    if m.company == 0 { ArmorClass::Unarmored } else { company_def(m.kind).armor }
}

fn cover_of(world: &World, m: &Man) -> Fx {
    let Vantage { cover, .. } = world.resource::<Works>().vantage(m.tile(), m.layer);
    cover.max(shelter(world, m.company, Layer::Walkway))
}

// Hunger and terms

/// A place someone can be shut up in.
struct Place {
    id: u64,
    owner: u64,
    team: u8,
    at: V2,
    /// How far out a besieger counts: a camp stands beyond bowshot of the walls.
    reach: Fx,
}

/// The place's own walls this near it are part of it.
const PRECINCT: Fx = fx!("20");
const CAMP_BEYOND_WALLS: Fx = fx!("14");

fn places(world: &mut World, field: &Field) -> Vec<Place> {
    let mut out = Vec::new();
    for (id, o, b) in world.query::<(&GameId, &Owner, &Building)>().iter(world) {
        let strong = matches!(b.kind, BuildingKind::Keep | BuildingKind::Camp | BuildingKind::GreatTower);
        if strong && b.standing() {
            out.push(Place {
                id: id.0,
                owner: o.0,
                team: field.team(o.0),
                at: b.centre(),
                reach: INVEST_REACH,
            });
        }
    }
    for (id, o, s) in world.query::<(&GameId, &Owner, &Site)>().iter(world) {
        if s.kind == SiteKind::City && o.0 != 0 {
            out.push(Place {
                id: id.0,
                owner: o.0,
                team: field.team(o.0),
                at: s.at.centre(),
                reach: INVEST_REACH,
            });
        }
    }
    for (o, b) in world.query::<(&Owner, &Building)>().iter(world) {
        if b.kind != BuildingKind::Wall || !b.standing() {
            continue;
        }
        for p in out.iter_mut().filter(|p| p.owner == o.0) {
            let gap = dist2(b.centre(), p.at);
            if gap <= PRECINCT * PRECINCT {
                p.reach = p.reach.max(fx_sqrt(gap) + CAMP_BEYOND_WALLS);
            }
        }
    }
    out.sort_unstable_by_key(|p| p.id);
    out
}

fn invest(world: &mut World) {
    let field = world.remove_resource::<Field>().unwrap_or_default();
    let tick = world.resource::<Tick>().0;
    for p in places(world, &field) {
        let siege = get::<Siege>(world, p.id).copied();
        let Some(e) = entity(world, p.id) else { continue };
        let Some(by) = besieger(world, &field, &p, siege.is_some()) else {
            if siege.is_some() {
                world.entity_mut(e).remove::<Siege>();
            }
            continue;
        };
        let Some(s) = siege.filter(|s| field.team(s.by) == field.team(by)) else {
            world.entity_mut(e).insert(Siege { by, since: tick, terms: Terms::None });
            continue;
        };
        match s.terms {
            Terms::Accepted => surrender(world, &field, &p, s.by),
            Terms::Offered { until } if tick >= until => {
                // Silence is an answer too.
                let until = tick + 90 * TICKS_PER_SECOND;
                world.entity_mut(e).insert(Siege { terms: Terms::Refused { until }, ..s });
                world
                    .resource_mut::<Chronicle>()
                    .0
                    .push(Event::TermsAnswered { place: p.id, accepted: false });
            }
            _ => {}
        }
    }
    world.insert_resource(field);
}

/// The player who has shut a place up, if anybody has: twice the defenders'
/// strength around it and no way left to another friendly store. Once closed, a
/// ring holds until it is thinner than three to two.
fn besieger(world: &World, field: &Field, p: &Place, closed: bool) -> Option<u64> {
    let mut inside = Fx::ZERO;
    let mut outside: Vec<(u8, u64, Fx)> = Vec::new();
    for band in field.bands.iter().filter(|b| !b.broken && company_def(b.kind).role != Role::Engine) {
        let men = field.of(band).iter().filter(|m| dist2(m.pos, p.at) <= p.reach * p.reach).count();
        let weight = strength_of(band.kind, men as i32);
        if weight == 0 {
            continue;
        }
        if band.team == p.team {
            inside += weight;
        } else {
            match outside.iter_mut().find(|o| o.1 == band.owner) {
                Some(o) => o.2 += weight,
                None => outside.push((band.team, band.owner, weight)),
            }
        }
    }
    // Allies besiege together; the strongest of them speaks.
    let total = |team: u8| -> Fx { outside.iter().filter(|o| o.0 == team).map(|o| o.2).sum() };
    let &(team, by, _) = outside.iter().max_by_key(|o| (total(o.0), o.2, std::cmp::Reverse(o.1)))?;
    let need = if closed { inside * fx!("1.5") } else { inside * 2 };
    (total(team) >= need.max(Fx::ONE) && !way_out(world, field, p, team)).then_some(by)
}

fn way_out(world: &World, field: &Field, p: &Place, enemy: u8) -> bool {
    let mut stores: HashSet<Tile> = HashSet::default();
    if let Some(mut q) = world.try_query::<(&GameId, &Owner, &Building)>() {
        for (_, _, b) in q
            .iter(world)
            .filter(|(id, o, b)| id.0 != p.id && b.standing() && b.def().store && field.team(o.0) == p.team)
            .filter(|(.., b)| dist2(b.centre(), p.at) > p.reach * p.reach)
        {
            stores.extend(saladin_sim::placement::border(b.kind, b.at, b.facing));
        }
    }
    if stores.is_empty() {
        return false;
    }
    let (map, works) = (world.resource::<Map>(), world.resource::<Works>());
    let ring: Vec<V2> =
        field.bands.iter().filter(|b| b.team == enemy && !b.broken).map(|b| b.anchor).collect();
    let open = |t: Tile| {
        map.passable(Domain::Land, t)
            && works.may_plan(p.team, (t, Layer::Ground), (t, Layer::Ground), false)
            && ring.iter().all(|a| dist2(*a, t.centre()) > BLOCKADE * BLOCKADE)
    };
    let mut line: Vec<Tile> = (-3..=3)
        .flat_map(|y| (-3..=3).map(move |x| Tile::under(p.at).step(x, y)))
        .filter(|&t| open(t))
        .collect();
    let mut seen: HashSet<Tile> = line.iter().copied().collect();
    let mut next = 0;
    while let Some(&t) = line.get(next).filter(|_| next < LOOK_FOR_WAY_OUT) {
        next += 1;
        if stores.contains(&t) {
            return true;
        }
        line.extend(STAIR_FOOT.map(|(x, y)| t.step(x, y)).into_iter().filter(|&s| open(s) && seen.insert(s)));
    }
    false
}

/// The garrison marches out with its arms, once `garrison` sees its new order,
/// and the place changes hands whole, with every wall around it.
fn surrender(world: &mut World, field: &Field, p: &Place, by: u64) {
    let tick = world.resource::<Tick>().0;
    let mut stores: Vec<(Fx, u64, V2)> = world
        .query::<(&GameId, &Owner, &Building)>()
        .iter(world)
        .filter(|(id, o, b)| id.0 != p.id && b.standing() && b.def().store && field.team(o.0) == p.team)
        .map(|(id, _, b)| (dist2(b.centre(), p.at), id.0, b.centre()))
        .collect();
    stores.sort_unstable_by_key(|s| (s.0, s.1));
    let near = |at: V2| dist2(at, p.at) <= p.reach * p.reach;
    let away = stores.iter().find(|s| !near(s.2)).map(|s| s.2);
    let camp = field.bands.iter().find(|b| b.owner == by && near(b.anchor)).map_or(p.at, |b| b.anchor);
    let map = world.resource::<Map>().clone();
    for band in field.bands.iter().filter(|b| b.team == p.team && field.of(b).iter().any(|m| near(m.pos))) {
        let to = away.unwrap_or_else(|| {
            let back = p.at.sub(camp);
            let far = if back == V2::ZERO { V2::new(Fx::ONE, Fx::ZERO) } else { back };
            p.at.add(far.scale(fx!("24") / far.len().max(Fx::ONE)))
        });
        let last = Fx::from_num(map.size() - 2);
        let to = V2::new(to.x.clamp(Fx::ONE, last), to.y.clamp(Fx::ONE, last));
        let Some(to) = map.nearest_open(Domain::Land, to, 12) else { continue };
        if let Some(mut o) = world.get_mut::<Orders>(band.entity) {
            let facing = o.now.facing;
            *o = Orders::stand(Order { task: Task::Withdraw, ..Order::stand(to, facing, tick) });
        }
    }
    let mut yielded: Vec<Entity> = Vec::new();
    for (e, id, o, b) in world.query::<(Entity, &GameId, &Owner, &Building)>().iter(world) {
        let wall = b.def().pen == Pen::Line || joins_walls(b.kind);
        if id.0 == p.id || (o.0 == p.owner && wall && near(b.centre())) {
            yielded.push(e);
        }
    }
    for e in yielded {
        let plan = world.get::<Building>(e).is_some_and(|b| b.state == BuildState::Blueprint);
        if plan {
            world.despawn(e);
        } else {
            world.entity_mut(e).insert(Owner(by)).remove::<Raising>();
        }
    }
    if let Some(e) = entity(world, p.id) {
        world.entity_mut(e).remove::<Siege>();
        if world.get::<Site>(e).is_some() {
            super::sites::pass_to(world, e, by);
        } else {
            world.entity_mut(e).insert(Owner(by));
        }
    }
    Works::rebuild(world);
}
