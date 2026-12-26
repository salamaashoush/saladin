//! The general: lays out the war on a small table, thinks some moves ahead, and
//! settles on one plan with a reason and a list of what would change its mind.

use super::eyes::{self, FRESH, HOME, foes_near, unseen, weigh};
use super::hand::{Hand, Own};
use super::{Desk, marshal, note};
use crate::*;
use saladin_sim::companies::Role;
use saladin_sim::mind::{
    Doubt, Goal, Lesson, Method, Plan, PlannedStep, Post, Reason, Seen, Spot, Step, Test, Turn, Want,
};
use saladin_sim::planner::breach::{Means, WayIn, keep_secs, way_in};
use saladin_sim::planner::odds::{Band, chance, points, power};
use saladin_sim::planner::war::{self, Act, CITY_FROM, HOSTS, Host, Place, Roads, War};
use saladin_sim::sight::Memory;
use saladin_sim::{BuildState, BuildingKind, Fx, Good, SiteKind, Tile, V2, company_def, dist, dist2, fx};

const SECOND: u64 = TICKS_PER_SECOND;
/// Tiles a second a host covers on the road.
const PACE: Fx = fx!("1.9");
/// Tiles within which companies seen apart are taken for one host.
const TOGETHER: i32 = 14;
/// Worth, in companies, a new plan must have over the old one to replace it
/// while the old one is young, and afterwards.
const FIRM: Fx = fx!("2.5");
const LOOSE: Fx = fx!("0.8");
/// How much better something else has to look, or how much worse the siege, before a
/// host marching on a castle is called off. A siege given up on the way has cost the
/// march and won nothing.
const SWORN: Fx = fx!("24");
/// Worth of striking where an ally strikes at the same time.
const TOGETHER_WORTH: Fx = fx!("2.5");
/// Worth over staying at home that makes a march worth the trouble.
const STIR: Fx = fx!("0.25");
/// Ticks a failed attempt is held against a place.
const GRUDGE: u64 = 300 * SECOND;
/// What a Keep and the people round it are worth against an assault, in companies.
const KEEP_GUARD: Fx = fx!("1.2");
/// Tiles before a castle where a host gathers itself.
const STAGE: i32 = 30;
/// Worth, in companies, of a siege that has begun to tell.
const BESET_WORTH: Fx = fx!("4");
/// Seconds a host lies before a castle it cannot break into.
pub const INVEST: u64 = 180;
/// Seconds men take to get aboard and off again.
const MOORING: u64 = 25;

/// A place on the table and what is known of it beyond the numbers.
struct About {
    at: V2,
    id: u64,
    owner: u64,
    spot: Spot,
    foes: Vec<Band>,
    way: Option<WayIn>,
    /// What it knows him to have built, for a castle.
    pieces: Vec<Memory>,
    keep: u64,
    /// Seconds our host needs to bring the Keep down once it stands before it.
    hew: Fx,
    walled: bool,
}

struct Table {
    war: War,
    roads: Roads,
    about: Vec<About>,
}

/// Places to be taken that a commander weighs against one another.
const SITES: usize = 11;
/// Tiles from the body of the host within which a company belongs to it.
const BODY: i32 = 55;
/// Tiles from which companies come in to a muster.
const CALLED: i32 = BODY * 2;

/// The companies that go where the plan goes.
pub struct Force {
    pub ids: Vec<u64>,
    /// Free as well, but too far off to be counted on.
    pub late: Vec<u64>,
    pub bands: Vec<Band>,
    pub at: V2,
    pub thirst: Fx,
    pub means: Means,
    pub horse: usize,
}

pub fn force(h: &Hand, mind: &Mind) -> Force {
    let of = |b: &&Own| !b.broken && b.points() >= fx!("0.3") && marshal::free_for_plan(mind, b.id);
    let mut all: Vec<&Own> = h.bands.iter().filter(of).collect();
    let mut late = Vec::new();
    let men: i32 = all.iter().map(|b| b.men).sum();
    let mut at = h.seat;
    if men > 0 {
        // The body of the host is where most of its men have most company.
        let sent = |b: &Own| marshal::duty(mind, b.id).is_some_and(|d| matches!(d.post, Post::Host | Post::Screen));
        let weight = |b: &Own| if sent(b) { b.men * 2 } else { b.men };
        let crowd = |p: V2| all.iter().filter(|b| dist2(b.at, p) <= 256).map(|b| weight(b)).sum::<i32>();
        at = all.iter().max_by_key(|b| (crowd(b.at), std::cmp::Reverse(b.id))).map_or(at, |b| b.at);
        // A host half way over the water is still one host.
        let crosses = |b: &Own| {
            !mind.wits.passages.is_empty() && marshal::duty(mind, b.id).is_some_and(|d| d.post == Post::Host)
        };
        let mut reach = BODY;
        // While a host gathers it is everybody who was called and not whichever part
        // of it happens to be the largest just now.
        if let Some(Step::Muster { at: place, .. }) = mind.plan.as_ref().and_then(|p| p.step()).map(|s| s.step) {
            (at, reach) = (place.centre(), CALLED);
        }
        let with = |b: &Own| dist2(b.at, at) <= reach * reach && !h.overseas(b.at, at) || crosses(b);
        late = all.iter().filter(|b| !with(b)).map(|b| b.id).collect();
        all.retain(|b| with(b));
    }
    let role = |r: Role| all.iter().filter(move |b| company_def(b.kind).role == r);
    let of_kind = |k| all.iter().filter(|b| b.kind == k).map(|b| b.men).sum::<i32>();
    Force {
        ids: all.iter().map(|b| b.id).collect(),
        late,
        bands: all.iter().map(|b| b.band()).collect(),
        at,
        thirst: all.iter().map(|b| b.thirst).max().unwrap_or(Fx::ZERO),
        means: Means {
            foot: role(Role::Foot).chain(role(Role::Missile)).map(|b| b.men).sum(),
            rams: of_kind(saladin_sim::CompanyKind::Ram),
            engines: of_kind(saladin_sim::CompanyKind::Mangonel),
            fire: of_kind(saladin_sim::CompanyKind::Naffatun) > 0,
        },
        horse: role(Role::Horse).count(),
    }
}

/// Chance, in hundredths, of beating these with those; full when nobody is there.
pub fn pct(ours: &[Band], theirs: &[Band]) -> u8 {
    if theirs.is_empty() {
        return if ours.is_empty() { 0 } else { 99 };
    }
    (saladin_sim::planner::odds::odds(ours, theirs) * 100).to_num::<i32>().clamp(0, 99) as u8
}

fn whole(bands: &[Band]) -> u8 {
    points(bands).round().to_num::<i32>().clamp(0, 99) as u8
}

pub fn think(world: &mut World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    if h.tick < 5 * SECOND || h.keep.is_none() && h.bands.is_empty() && h.buildings.is_empty() {
        return;
    }
    let f = force(h, mind);
    mind.wits.lessons.retain(|l| h.tick - l.tick < GRUDGE);
    let urgent = urgent(desk, h, mind, &f);
    if let Some(p) = urgent {
        let same = mind.plan.as_ref().is_some_and(|o| {
            o.goal == p.goal && (o.reason == p.reason || dist2(o.place.centre(), p.place.centre()) < 400)
        });
        if !same {
            take_up(h, mind, p);
        }
        return;
    }
    // A beaten army is brought home before anything else is asked of it.
    if h.tick < mind.wits.rest_until || mind.plan.as_ref().is_some_and(|p| p.goal == Goal::Recover) {
        return;
    }
    if f.bands.is_empty() {
        if mind.plan.is_none() {
            take_up(h, mind, settle(h, Reason::Growing));
        }
        return;
    }
    // Men do not stand on a shore no ship of theirs can come to.
    if !desk.sails && !h.hulls.is_empty() && mind.plan.as_ref().is_some_and(|p| h.overseas(f.at, p.place.centre())) {
        drop_plan(h, mind, Reason::SeaHeld);
        take_up(h, mind, settle(h, Reason::SeaHeld));
        return;
    }
    for r in &mut mind.wits.rivals {
        // His yards make good what he has lost.
        r.slain = (r.slain - Fx::from_num(h.skill.think) / (150 * SECOND) as i64).max(Fx::ZERO);
    }
    wonder(h, mind);
    let table = lay_out(world, desk, h, mind, &f);
    let depth = h.skill.depth;
    let boldness = 95 - h.ch.nerve.min(90);
    let lines = war::Mind { roads: &table.roads, boldness }.weigh(&table.war, depth);
    let stay = lines.iter().find(|l| l.act == Act::Wait).map_or(Fx::ZERO, |l| l.worth);
    let worth_of = |place: V2, goal: Goal| {
        lines.iter().find_map(|l| match l.act {
            Act::Go(i) => {
                let a = &table.about[usize::from(i)];
                (goal_at(a) == goal && dist2(a.at, place) < 200).then_some(l.worth - stay)
            }
            Act::Wait => None,
        })
    };
    let current = mind.plan.as_mut().map(|p| {
        // A change has to last before it counts in full: one glimpse of a few
        // men on a hill does not turn an army round.
        p.worth = match p.goal {
            Goal::Settle | Goal::Fortify | Goal::Recover | Goal::Learn => Fx::ZERO,
            // His hold on the City does him no good while we lie here.
            Goal::Besiege if get::<Cause>(world, p.against).is_some_and(|c| c.beset(h.tick)) => p.worth.max(BESET_WORTH),
            // Already there: what it was worth to come is what it is worth to stay.
            _ if dist2(table.about[usize::from(table.war.ours.at)].at, p.place.centre()) < 200 => p.worth,
            g => worth_of(p.place.centre(), g).map_or(p.worth - fx!("0.5"), |w| (p.worth * 3 + w.clamp(fx!("-20"), fx!("20"))) / 4),
        };
        let (worth, gain) = (p.worth, p.worth.max(Fx::ZERO));
        let young = h.tick - p.made < h.ch.patience * 2 * SECOND;
        // What is nearly reached is not let go for something half as good again
        // at the other end of the country.
        let near = if dist2(f.at, p.place.centre()) < 3600 { FIRM } else { Fx::ZERO };
        // Nor is a host turned back that has been called up against a castle: what makes
        // that hopeless is among the doubts.
        let sworn = p.goal == Goal::Besiege;
        let firm = near + if sworn { SWORN } else if young { FIRM * 2 + gain } else { LOOSE + gain / 4 };
        let least = if sworn { -SWORN } else { -FIRM };
        (p.goal, p.place.centre(), worth, firm, least)
    });
    see_the_castle(desk, h, mind, &f, &table);
    let tied = city_is_eyed(h, mind);
    let dogged = dogged(h, mind, &f);
    let mut best: Option<Plan> = None;
    let mut look: Option<Plan> = None;
    for l in &lines {
        let Act::Go(i) = l.act else { break };
        let a = &table.about[usize::from(i)];
        // An open place is work for one company, not for the host.
        let errand = matches!(a.spot, Spot::Site(k) if k != SiteKind::City) && a.foes.is_empty() && f.ids.len() > 1;
        // Nor does it run after a patrol, or after riders with nobody to ride them down.
        let small = points(&a.foes);
        let far = dist(a.at, f.at) > 60;
        let swift = f.horse == 0 && a.foes.iter().all(|b| company_def(b.kind).role == Role::Horse);
        let chase = a.spot == Spot::Field && (small < fx!("0.7") || far && small < fx!("1.6") || swift);
        // One company alone has no business at the other end of the country.
        let alone = f.ids.len() < 2 && h.secs() < 600 && table.roads.secs(table.war.ours.at, i) > 50;
        if i == table.war.home || errand || chase || alone {
            continue;
        }
        let mut worth = l.worth - stay;
        let goal = goal_at(a);
        if goal == Goal::Besiege && (tied || dogged && dist(a.at, f.at) > DOGGED) {
            continue;
        }
        let place = Tile::under(a.at);
        let sore = mind.wits.lessons.iter().filter(|k| k.goal == goal && dist2(k.place.centre(), a.at) < 200).count();
        worth -= Fx::from_num(sore as i32 * 3);
        // Going back and forth between two places is how an army wears itself out.
        if mind.wits.left.is_some_and(|(t, tick)| h.tick < tick + 150 * SECOND && dist2(t.centre(), a.at) < 200) {
            worth -= fx!("2");
        }
        let asked = mind.wits.asks.iter().find(|k| k.want == Want::Attack && dist2(k.at, a.at) < 625).map(|k| k.player);
        if asked.is_some() {
            worth += TOGETHER_WORTH;
        }
        let hope = (l.chance * 100).to_num::<i32>().clamp(0, 99) as u8;
        if worth < STIR || hope < h.ch.nerve + h.skill.care || best.as_ref().is_some_and(|b| b.worth >= worth) {
            continue;
        }
        if let Some(mut p) = devise(desk, h, mind, &f, (a, hope), goal, place) {
            (p.worth, p.hope) = (worth, hope);
            let last = h.cause.left * 4 < saladin_sim::cause::CAUSE_START && p.goal != Goal::Learn;
            if let Some(player) = asked {
                p.reason = Reason::AllyAsked { player };
            } else if last {
                p.reason = Reason::CauseRunningOut;
            }
            // Whatever has to be looked at first leaves the host free meanwhile.
            let slot = if p.goal == Goal::Learn { &mut look } else { &mut best };
            *slot = Some(p);
        }
    }
    if let Some(p) = look {
        let place = p.place;
        if best.is_some() && mind.wits.question != Some(place) {
            note(mind, h.tick, &p, Turn::Began, p.reason);
        }
        mind.wits.question = Some(place);
        best = best.or(Some(p));
    }
    match (best, current) {
        (Some(p), Some((goal, at, worth, firm, _))) => {
            let same = goal == p.goal && dist2(at, p.place.centre()) < 200;
            let idle = matches!(goal, Goal::Settle | Goal::Fortify) || goal == Goal::Learn && p.goal != Goal::Learn;
            if !same && (idle || p.worth > worth + firm) {
                take_up(h, mind, p);
            }
        }
        (Some(p), None) => take_up(h, mind, p),
        (None, Some((goal, _, worth, _, least))) if worth < least && !matches!(goal, Goal::Settle | Goal::Fortify | Goal::Recover) => {
            let reason = stay_because(&table, h);
            drop_plan(h, mind, reason);
            take_up(h, mind, settle(h, reason));
        }
        (None, None) => take_up(h, mind, settle(h, stay_because(&table, h))),
        (None, Some(_)) => {}
    }
}

/// Nobody plans a war against a castle he has not looked at: somebody is sent
/// there before it is known whether anything will come of it.
fn wonder(h: &Hand, mind: &mut Mind) {
    if mind.wits.question.is_some() || h.secs() < 420 {
        return;
    }
    let near = mind.wits.rivals.iter().min_by_key(|r| (dist2(r.seat.centre(), h.seat), r.player));
    if let Some(r) = near.filter(|r| r.seen == 0 || h.tick - r.seen > 240 * SECOND) {
        mind.wits.question = Some(r.seat);
    }
}

/// A host sent against a castle nobody had seen from near chooses its way in
/// once the walls are before it.
fn see_the_castle(desk: &mut Desk, h: &Hand, mind: &mut Mind, f: &Force, table: &Table) {
    let blind = |p: &Plan| {
        !p.steps.iter().any(|s| matches!(s.step, Step::Breach { .. } | Step::Storm { .. } | Step::Offer { .. }))
    };
    let ahead = |p: &Plan| p.steps.iter().skip(usize::from(p.at)).copied().collect::<Vec<_>>();
    // It set out for an open town, and finds a wall where he remembers none.
    let misled = |p: &Plan| {
        let left = ahead(p);
        let walled = table.about.iter().any(|a| {
            a.spot == Spot::Seat && a.owner == p.against && a.keep != 0 && a.way.as_ref().is_none_or(|w| !w.blows.is_empty())
        });
        walled && left.iter().any(|s| matches!(s.step, Step::Storm { .. })) && !left.iter().any(|s| matches!(s.step, Step::Breach { .. }))
    };
    let Some(old) = mind.plan.as_ref().filter(|p| p.goal == Goal::Besiege && (blind(p) || misled(p))) else { return };
    let (against, hope) = (old.against, old.hope);
    let Some(a) = table.about.iter().find(|a| a.spot == Spot::Seat && a.owner == against && a.keep != 0) else { return };
    if let Some(p) = devise(desk, h, mind, f, (a, hope.max(75)), Goal::Besiege, Tile::under(a.at)).filter(|p| p.goal == Goal::Besiege) {
        let old = mind.plan.as_mut().expect("read above");
        (old.steps, old.method, old.reason, old.at, old.since) = (p.steps, p.method, p.reason, 0, h.tick);
        mind.wits.leg = None;
    }
}

fn goal_at(a: &About) -> Goal {
    match a.spot {
        Spot::Site(_) => Goal::Claim,
        Spot::Seat | Spot::Camp => Goal::Besiege,
        _ => Goal::Meet,
    }
}

/// Why it stays where it is: the strongest thing it would have to face, or that
/// time is on its side.
fn stay_because(t: &Table, h: &Hand) -> Reason {
    let theirs = t.war.theirs.iter().map(|x| x.power).max().unwrap_or_default().round().to_num::<i32>().clamp(0, 99) as u8;
    let ours = t.war.ours.power.round().to_num::<i32>().clamp(0, 99) as u8;
    if h.secs() as i32 > CITY_FROM && t.about.iter().any(|a| a.spot == Spot::Site(SiteKind::City) && a.owner == h.player) {
        Reason::CityOurs
    } else if theirs > ours {
        Reason::Stronger { ours, theirs }
    } else if h.secs() > 300 && t.about.iter().any(|a| a.spot == Spot::Seat && a.walled) {
        Reason::TooStrong
    } else {
        Reason::Growing
    }
}

pub fn settle(h: &Hand, reason: Reason) -> Plan {
    let goal = if h.ch.stone >= 60 && h.secs() > 240 { Goal::Fortify } else { Goal::Settle };
    blank(h, goal, Method::Direct, Spot::Home, h.seat, reason)
}

fn blank(h: &Hand, goal: Goal, method: Method, spot: Spot, at: V2, reason: Reason) -> Plan {
    Plan {
        goal,
        method,
        subject: 0,
        against: 0,
        spot,
        place: Tile::under(at),
        reason,
        doubts: Vec::new(),
        steps: Vec::new(),
        at: 0,
        made: h.tick,
        since: h.tick,
        hope: 99,
        worth: Fx::ZERO,
    }
}

pub fn take_up(h: &Hand, mind: &mut Mind, plan: Plan) {
    let quiet = |g: Goal| matches!(g, Goal::Settle | Goal::Fortify);
    if let Some(old) = mind.plan.take()
        && !quiet(old.goal)
        && !quiet(plan.goal)
        && old.goal != Goal::Learn
        && old.goal != Goal::Recover
    {
        mind.wits.left = Some((old.place, h.tick));
        let why = if pressing(&plan.reason) { plan.reason } else { Reason::Better };
        note(mind, h.tick, &old, Turn::Dropped, why);
    }
    let again = mind.journal.last().is_some_and(|t| t.goal == plan.goal && t.place == plan.place && t.turn == Turn::Began);
    if !(again && quiet(plan.goal)) {
        note(mind, h.tick, &plan, Turn::Began, plan.reason);
    }
    mind.wits.leg = None;
    mind.wits.set_out = h.bands.iter().map(Own::points).sum();
    mind.plan = Some(plan);
}

/// Reasons that explain on their own why something else was let go.
fn pressing(r: &Reason) -> bool {
    matches!(
        r,
        Reason::HomeThreatened { .. } | Reason::AllyPressed { .. } | Reason::Weary { .. } | Reason::Stronger { .. } | Reason::CityBleeds
    )
}

pub fn drop_plan(h: &Hand, mind: &mut Mind, reason: Reason) {
    if let Some(old) = mind.plan.take() {
        mind.wits.left = Some((old.place, h.tick));
        note(mind, h.tick, &old, Turn::Dropped, reason);
    }
}

/// A plan has come to its end, one way or the other.
pub fn close(h: &Hand, mind: &mut Mind, won: bool, reason: Reason) {
    let Some(old) = mind.plan.take() else { return };
    note(mind, h.tick, &old, if won { Turn::Won } else { Turn::Failed }, reason);
    if !won {
        mind.wits.lessons.push(Lesson { goal: old.goal, method: old.method, place: old.place, tick: h.tick });
    }
    mind.wits.surprised = true;
}

/// What cannot wait for the long view: home in danger, an ally besieged, men
/// at the end of their strength.
fn urgent(desk: &mut Desk, h: &Hand, mind: &Mind, f: &Force) -> Option<Plan> {
    let near = foes_near(h, mind, h.seat, HOME, FRESH * 3);
    let theirs = points(&near);
    let guard = at_post(h, mind, Post::Guard);
    // A few riders are the guard's business; they do not turn a host round.
    let away = dist(f.at, h.seat) > 60;
    let least = if away { fx!("1.6") } else { fx!("0.8") };
    let already = mind.plan.as_ref().filter(|p| p.goal == Goal::Meet && matches!(p.reason, Reason::HomeThreatened { .. }));
    if already.is_some() && theirs > Fx::ZERO {
        return already.cloned();
    }
    if theirs >= least && pct(&guard, &near) < h.ch.nerve {
        let reach = if away { 400 } else { 70 };
        let ours: Vec<Band> = h.bands.iter().filter(|b| !b.broken && dist(b.at, h.seat) < reach).map(Own::band).collect();
        let hope = pct(&ours, &near);
        let foe = nearest_foe(h, mind, h.seat, HOME)?;
        let reason = Reason::HomeThreatened { theirs: whole(&near).max(1) };
        let mut p = if hope >= h.ch.nerve.saturating_sub(8) || h.ch.pride >= 95 {
            let mut p = blank(h, Goal::Meet, Method::Direct, Spot::Field, foe.at, reason);
            p.steps.push(step(Step::Strike { at: Tile::under(foe.at) }, Test::Cleared { at: Tile::under(foe.at) }, 90));
            p.doubts = vec![Doubt::OddsBelow { pct: h.ch.nerve.saturating_sub(22) }];
            p
        } else {
            // Not to be met in the open: stand at home where the walls, the
            // towers and every new company count for us.
            let ground = desk.study.ground();
            let post = ground.stand_off(h.seat, foe.at, Fx::from_num(6));
            let mut p = blank(h, Goal::Meet, Method::Stand, Spot::Home, post, reason);
            p.steps.push(step(Step::Hold { at: Tile::under(post) }, Test::Cleared { at: Tile::under(h.seat) }, 600));
            p
        };
        (p.against, p.hope) = (foe.owner, hope);
        return Some(p);
    }
    let help = ally_in_need(h, mind);
    if let Some((ally, at, reason)) = help {
        let foes = foes_near(h, mind, at, fx!("34"), FRESH * 6);
        let hope = pct(&f.bands, &foes);
        let field = desk.field(at);
        let far = desk.study.ground().walk(&field, f.at);
        if !f.bands.is_empty() && hope + 10 >= h.ch.nerve && far.is_some_and(|d| d < 260) {
            let mut p = blank(h, Goal::Relieve, Method::Direct, Spot::Field, at, reason);
            let t = Tile::under(at);
            p.steps = vec![
                step(Step::Move { to: t }, Test::Arrived, travel(far.unwrap_or_default())),
                step(Step::Strike { at: t }, Test::Cleared { at: t }, 90),
            ];
            p.doubts = vec![
                Doubt::OddsBelow { pct: h.ch.nerve.saturating_sub(20) },
                Doubt::HomeUnder { companies: 1 },
                Doubt::After { tick: h.tick + 300 * SECOND },
            ];
            (p.against, p.hope, p.subject) = (0, hope, ally);
            return Some(p);
        }
    }
    if let Some(p) = city_in_need(desk, h, mind, f) {
        return Some(p);
    }
    let away = dist(f.at, h.seat) > 26;
    let whole_now: Fx = h.bands.iter().map(Own::points).sum();
    let lost = mind.wits.set_out - whole_now;
    let worn = lost > mind.wits.set_out * fx!("0.45") && mind.wits.set_out >= 2;
    let weary = points(&f.bands) < Fx::ONE && h.bands.iter().any(|b| b.broken);
    if away && (worn || weary) && !mind.plan.as_ref().is_some_and(|p| p.goal == Goal::Recover) {
        let lost = lost.round().to_num::<i32>().clamp(1, 20) as u8;
        return Some(recover(h, Reason::Weary { lost }));
    }
    None
}

fn at_post(h: &Hand, mind: &Mind, post: Post) -> Vec<Band> {
    h.bands.iter().filter(|b| marshal::duty(mind, b.id).is_some_and(|d| d.post == post)).map(Own::band).collect()
}

/// How near the enemy comes to a place before its lord calls for the host, and
/// how far off he must be before the host may leave it.
const ALARM: Fx = fx!("24");
pub const SAVED: Fx = fx!("30");

/// How far from the City a host is still waiting for ours to leave it.
const LURKING: Fx = fx!("75");

/// How near a host is that has to be dealt with before ours goes anywhere.
const DOGGED: Fx = fx!("40");

/// An army that weighs as much as half of ours stands beside it. Whoever turns his
/// back on that to march on a castle has it behind him all the way.
fn dogged(h: &Hand, mind: &Mind, f: &Force) -> bool {
    points(&foes_near(h, mind, f.at, DOGGED, FRESH * 2)) * 2 >= points(&f.bands)
}

/// The City is ours, and somebody is near who would take it from the garrison as
/// soon as the host had turned its back.
fn city_is_eyed(h: &Hand, mind: &Mind) -> bool {
    let Some(city) = mind.wits.holdings.iter().find(|s| s.kind == SiteKind::City && s.owner == h.player) else { return false };
    let foes = foes_near(h, mind, city.at.centre(), LURKING, FRESH * 6);
    // Of all who are in it now only one company would stay behind.
    let stays = at_post(h, mind, Post::Wall).into_iter().min_by_key(|b| (points(&[*b]) - marshal::KEEPERS).abs());
    points(&foes) >= Fx::ONE && pct(stays.as_slice(), &foes) <= 70
}

/// Our own men in the City cannot hold it alone, and the host can still help.
fn city_in_need(desk: &mut Desk, h: &Hand, mind: &Mind, f: &Force) -> Option<Plan> {
    let city = mind.wits.holdings.iter().find(|s| s.kind == SiteKind::City && s.owner == h.player)?;
    let at = city.at.centre();
    // A host nearer his Keep than the City helps it more there than by running back, and
    // one that has just failed to save it is not sent again as it is.
    let storming = mind.plan.as_ref().is_some_and(|p| p.goal == Goal::Besiege && dist(f.at, p.place.centre()) < dist(f.at, at).max(fx!("70")));
    let beaten = mind.wits.lessons.iter().any(|l| {
        l.goal == Goal::Relieve && h.tick - l.tick < 90 * SECOND && dist2(l.place.centre(), at) < 400
    });
    let spent = h.tick < mind.wits.rest_until || mind.plan.as_ref().is_some_and(|p| p.goal == Goal::Recover);
    if storming || beaten || spent {
        return None;
    }
    let foes = foes_near(h, mind, at, ALARM, FRESH * 3);
    let garrison = at_post(h, mind, Post::Wall);
    // A patrol may kill the garrison but cannot claim the City.
    let few = points(&foes) * 2 < saladin_sim::cause::CLAIM_CITY;
    if few || f.bands.is_empty() || pct(&garrison, &foes) > 70 {
        return None;
    }
    let mut all = f.bands.clone();
    all.extend(garrison);
    let hope = pct(&all, &foes);
    let far = desk.study.ground().walk(&desk.field(at), f.at)?;
    if hope < h.ch.nerve || far > 240 {
        return None;
    }
    let (ours, theirs) = (whole(&all), whole(&foes));
    let mut p = blank(h, Goal::Relieve, Method::Direct, Spot::Site(SiteKind::City), at, Reason::Outnumbered { ours, theirs });
    p.steps = vec![step(Step::Strike { at: city.at }, Test::Cleared { at: city.at }, travel(far) + 90)];
    p.doubts = vec![Doubt::OddsBelow { pct: h.ch.nerve.saturating_sub(18) }];
    (p.hope, p.subject) = (hope, city.site);
    Some(p)
}

pub fn recover(h: &Hand, reason: Reason) -> Plan {
    let mut p = blank(h, Goal::Recover, Method::Direct, Spot::Home, h.seat, reason);
    p.steps = vec![step(Step::Withdraw, Test::Arrived, 150)];
    p
}

fn ally_in_need(h: &Hand, mind: &Mind) -> Option<(u64, V2, Reason)> {
    let ask = mind.wits.asks.iter().filter(|a| a.want == Want::Help && h.tick - a.tick < 60 * SECOND).max_by_key(|a| a.tick);
    ask.map(|a| (a.player, a.at, Reason::AllyPressed { player: a.player }))
}

pub struct Foe {
    pub at: V2,
    pub owner: u64,
}

pub fn nearest_foe(h: &Hand, mind: &Mind, at: V2, reach: Fx) -> Option<Foe> {
    mind.sightings
        .iter()
        .filter(|s| matches!(s.what, Seen::Company { .. }) && h.tick - s.tick <= FRESH * 3 && !s.lost)
        .filter(|s| dist2(s.at, at) <= reach * reach)
        .min_by_key(|s| (dist2(s.at, at), s.id))
        .map(|s| Foe { at: s.at, owner: s.owner })
}

pub fn step(step: Step, test: Test, secs: u64) -> PlannedStep {
    PlannedStep { step, test, patience: secs * SECOND }
}

/// Seconds allowed for a march of this many tiles.
/// Seconds until its ships have brought the last of so many companies over, beyond
/// what the way of so many tiles takes the first.
fn ferried(h: &Hand, companies: usize, way: Fx) -> u64 {
    let barge = company_def(saladin_sim::CompanyKind::Barge);
    let trips = companies.div_ceil(h.hulls.len().max(1) * usize::from(barge.cargo)) as u64;
    let there = (way / barge.speed).to_num::<u64>();
    trips * MOORING + trips.saturating_sub(1) * there * 2
}

fn travel(tiles: Fx) -> u64 {
    (tiles / PACE * fx!("1.8")).to_num::<u64>() + 25
}

/// Everything it believes, laid out as places, hosts and roads.
fn lay_out(world: &mut World, desk: &mut Desk, h: &Hand, mind: &Mind, f: &Force) -> Table {
    let ground = desk.study.ground();
    let memory: Vec<Memory> =
        world.resource::<Vision>().0.get(usize::from(h.team)).map_or(Vec::new(), |s| s.memory.clone());
    let mut about: Vec<About> = Vec::new();
    let mut places: Vec<Place> = Vec::new();
    let hosts = hosts(h, mind);
    let mut quality = Fx::ONE;
    let every: Vec<Band> = mind.sightings.iter().filter_map(|s| weigh(h, s)).collect();
    if !every.is_empty() && !f.bands.is_empty() {
        let (us, them) = (power(&f.bands, &every), power(&every, &f.bands));
        let (a, b) = (points(&f.bands), points(&every));
        // A patrol says nothing about what his host is made of.
        if a > Fx::ZERO && b >= Fx::ONE && them > Fx::ZERO {
            quality = (us / a) / (them / b).max(fx!("0.1"));
        }
    }
    let quality = quality.clamp(fx!("0.65"), fx!("1.6"));
    let spare: Fx = h.bands.iter().filter(|b| !f.ids.contains(&b.id) && !b.broken && dist(b.at, h.seat) < 30).map(Own::points).sum();
    let walls = h.buildings.iter().filter(|p| p.b.standing() && matches!(p.b.kind, BuildingKind::Wall | BuildingKind::Palisade)).count();
    about.push(About { at: h.seat, id: 0, owner: h.player, spot: Spot::Home, foes: Vec::new(), way: None, pieces: Vec::new(), keep: 0, hew: Fx::ZERO, walled: walls > 20 });
    places.push(Place {
        ground: war::Ground::Seat,
        hold: Fx::ONE,
        yields: Fx::ZERO,
        fort: if walls > 20 { fx!("2") } else { fx!("1.3") },
        siege: if walls > 20 { 240 } else { 110 },
        hew: 100,
        guard: spare * quality + KEEP_GUARD,
        crowned: false,
        toil: Fx::ZERO,
    });
    let shrines = crate::systems::great_works(world);
    let home_field = desk.field(h.seat);
    let nearest = mind
        .wits
        .rivals
        .iter()
        .filter_map(|r| Some((ground.walk(&home_field, r.seat.centre())?, r.player)))
        .min()
        .map(|r| r.1);
    for r in &mind.wits.rivals {
        let at = r.seat.centre();
        let theirs: Vec<Memory> = memory.iter().filter(|m| m.owner == r.player).copied().collect();
        let walled = theirs.iter().filter(|m| m.kind == BuildingKind::Wall || m.kind == BuildingKind::Palisade).count() > 8;
        let keep = theirs.iter().find(|m| m.kind == BuildingKind::Keep && m.state == BuildState::Standing).map_or(0, |m| m.id);
        let close = nearest == Some(r.player) || mind.plan.as_ref().is_some_and(|p| p.against == r.player);
        let way = if keep != 0 && close { way_in(desk.map, &theirs, r.seat, f.at, &f.means) } else { None };
        let (fort, siege) = match &way {
            Some(w) => (Fx::ONE + Fx::from_num(w.towers.min(4)) / 4 + if walled { fx!("0.4") } else { fx!("0.15") }, w.secs),
            None if keep != 0 && close => (Fx::from_num(3), Fx::from_num(600)),
            None => (fx!("1.4"), Fx::from_num(150)),
        };
        // The Keep itself has to be carried once we stand before it.
        let hew = theirs.iter().find(|m| m.id == keep).map_or(Some(fx!("100")), |m| keep_secs(m, &f.bands));
        let hew = hew.unwrap_or(fx!("900")).min(fx!("900"));
        let siege = (siege + fx!("60")).to_num::<i32>().clamp(60, 900) as u16;
        let hidden = unseen(h, mind, r.player);
        about.push(About { at, id: r.player, owner: r.player, spot: Spot::Seat, foes: Vec::new(), way, pieces: theirs, keep, hew, walled });
        places.push(Place {
            ground: war::Ground::Seat,
            hold: -Fx::ONE,
            // His finished great work wears us down for as long as it stands.
            yields: if shrines.iter().any(|g| g.owner == r.player && g.finished()) { fx!("0.35") } else { Fx::ZERO },
            fort,
            siege,
            hew: hew.to_num::<i32>().clamp(30, 900) as u16,
            guard: hidden + KEEP_GUARD,
            crowned: crowned(mind, r.player),
            toil: Fx::ZERO,
        });
    }
    let held: Fx = at_post(h, mind, Post::Wall).iter().map(|b| points(&[*b])).sum::<Fx>() * quality;
    // Those who hold the City go with the host when it goes for a decision.
    let released = if h.skill.arts > 0 { (held - marshal::KEEPERS).max(Fx::ZERO) } else { Fx::ZERO };
    let held = held - released;
    let friendly = |owner: u64| owner == h.player || h.allies().any(|a| a == owner);
    let open = h.rules.has(saladin_sim::Rules::CAMPAIGN) && h.secs() as i32 >= CITY_FROM - h.skill.foresight;
    let mut sites = mind.wits.holdings.clone();
    sites.retain(|s| if s.kind == SiteKind::City { open } else { !friendly(s.owner) });
    // The City is weighed however many villages lie nearer.
    sites.sort_by_key(|s| (s.kind != SiteKind::City, ground.walk(&home_field, s.at.centre()).unwrap_or(Fx::MAX), s.site));
    for s in sites.into_iter().take(SITES) {
        let friendly = friendly(s.owner);
        let greed = Fx::from_num(i32::from(h.ch.thrift) + 40) / 100;
        let yields = match s.kind {
            SiteKind::City => fx!("0.8"),
            SiteKind::Village => fx!("0.3") * greed,
            SiteKind::Khan => fx!("0.28") * greed,
            SiteKind::Well => fx!("0.12"),
        };
        about.push(About {
            at: s.at.centre(),
            id: s.site,
            owner: s.owner,
            spot: Spot::Site(s.kind),
            foes: Vec::new(),
            way: None,
            pieces: Vec::new(),
            keep: 0,
            hew: Fx::ZERO,
            walled: false,
        });
        places.push(Place {
            ground: war::Ground::Site(s.kind),
            hold: if friendly { Fx::ONE } else if s.owner == 0 { Fx::ZERO } else { fx!("-0.8") },
            yields,
            fort: Fx::ONE,
            siege: 30,
            hew: 0,
            guard: match s.kind {
                SiteKind::City if s.owner == 0 => fx!("1.8"),
                SiteKind::City if s.owner == h.player => held,
                _ => Fx::ZERO,
            },
            crowned: false,
            toil: Fx::ZERO,
        });
    }
    let open = |at, id, owner, foes| (
        About { at, id, owner, spot: Spot::Field, foes, way: None, pieces: Vec::new(), keep: 0, hew: Fx::ZERO, walled: false },
        Place {
            ground: war::Ground::Open,
            hold: Fx::ZERO,
            yields: Fx::ZERO,
            fort: Fx::ONE,
            siege: 0,
            hew: 0,
            guard: Fx::ZERO,
            crowned: false,
            toil: Fx::ZERO,
        },
    );
    let mut theirs = [Host { at: 0, power: Fx::ZERO }; HOSTS];
    for (slot, x) in theirs.iter_mut().zip(hosts) {
        let near = about[1..].iter().position(|a| dist2(a.at, x.at) < 196).map(|i| i + 1);
        let at = near.unwrap_or_else(|| {
            let (a, p) = open(x.at, x.id, x.owner, Vec::new());
            about.push(a);
            places.push(p);
            about.len() - 1
        });
        about[at].foes.extend(x.bands);
        *slot = Host { at: at as u8, power: x.power };
    }
    let here = if dist2(f.at, h.seat) < 400 {
        0
    } else {
        about[1..].iter().position(|a| dist2(a.at, f.at) < 144).map_or_else(
            || {
                let (a, p) = open(f.at, 0, h.player, Vec::new());
                about.push(a);
                places.push(p);
                about.len() - 1
            },
            |i| i + 1,
        )
    };
    let n = about.len();
    let mut roads = Roads::new(n);
    let fixed = |a: &About| !matches!(a.spot, Spot::Field);
    for a in 0..n {
        for b in 0..a {
            // Fields are measured from the places that stay where they are.
            let from = if fixed(&about[a]) { a } else { b };
            let to = if from == a { b } else { a };
            let tiles = if fixed(&about[from]) {
                ground.walk(&desk.field(about[from].at), about[to].at)
            } else {
                Some(dist(about[a].at, about[b].at) * fx!("1.4"))
            };
            if let Some(d) = tiles {
                let water = if h.overseas(about[a].at, about[b].at) { ferried(h, f.ids.len(), d) } else { 0 };
                roads.set(a, b, ((d / PACE).to_num::<i32>() + water as i32).clamp(1, 60_000) as u16);
            }
        }
    }
    let from_host = desk.field(about[here].at);
    let water = h.rules.has(saladin_sim::Rules::WATER);
    for (a, p) in about.iter().zip(places.iter_mut()) {
        let way = ground.way(&from_host, a.at);
        let (dry, _) = ground.thirst(&way, PACE, f.thirst);
        if water && dry > 60 {
            p.toil = ((dry - fx!("60")) / 200).min(fx!("0.35"));
        }
    }
    let ours: Fx = points(&f.bands) * quality + released;
    let (led, cap) = commands::strength_led(world, h.player);
    // Full stores behind a full host raise the fallen again within minutes.
    let full = led + Fx::ONE > cap;
    let rich = [(Good::Food, 300), (Good::Gold, 150), (Good::Wood, 300)].iter().all(|&(g, n)| h.has(g) >= n);
    let cause = |c: i32| Fx::from_num(c) / 10_000;
    let theirs_left = mind
        .wits
        .rivals
        .iter()
        .filter_map(|r| get::<Cause>(world, r.player).map(|c| c.left))
        .max()
        .unwrap_or(saladin_sim::cause::CAUSE_START);
    let war = War {
        clock: h.secs() as i32,
        until: h.secs() as i32 + war::HORIZON,
        places,
        ours: Host { at: here as u8, power: ours },
        theirs,
        grow: [if full { Fx::ZERO } else { fx!("0.4") * quality }, fx!("0.4")],
        cause: [cause(h.cause.left), cause(theirs_left)],
        home: 0,
        dear: if full && rich { fx!("0.5") } else { Fx::ONE },
        banked: Fx::ZERO,
    };
    Table { war, roads, about }
}

struct Cluster {
    at: V2,
    id: u64,
    owner: u64,
    bands: Vec<Band>,
    power: Fx,
}

/// Enemy hosts as it believes them to be. A company not seen for a while may
/// have moved, so it is counted with whatever it could have joined: a lone party
/// near where an army was last seen is not alone.
fn hosts(h: &Hand, mind: &Mind) -> Vec<Cluster> {
    let mut out: Vec<Cluster> = Vec::new();
    let mut all: Vec<_> = mind.sightings.iter().filter(|s| matches!(s.what, Seen::Company { .. })).collect();
    all.sort_by_key(|s| (std::cmp::Reverse(s.tick), s.id));
    for s in all {
        let Some(b) = weigh(h, s) else { continue };
        // Whoever holds a place is taken to be there still.
        let holds = mind.wits.holdings.iter().any(|p| p.owner == s.owner && p.kind == SiteKind::City && dist2(p.at.centre(), s.at) < 400);
        let sure = s.confidence(h.tick).max(if holds { fx!("0.85") } else { Fx::ZERO });
        if s.owner == 0 || sure < fx!("0.12") {
            continue;
        }
        let reach = Fx::from_num(TOGETHER) + s.drift(h.tick).min(Fx::from_num(TOGETHER));
        let power = points(&[b]) * sure;
        match out.iter_mut().find(|c| dist2(c.at, s.at) <= reach * reach && !h.hostile_to_each_other(c.owner, s.owner)) {
            Some(c) => {
                c.bands.push(b);
                c.power += power;
            }
            None => out.push(Cluster { at: s.at, id: s.id, owner: s.owner, bands: vec![b], power }),
        }
    }
    out.sort_by_key(|c| (std::cmp::Reverse(c.power), c.id));
    out.truncate(HOSTS);
    out
}

/// Turn a line on the table into steps on the ground.
fn devise(desk: &mut Desk, h: &Hand, mind: &Mind, f: &Force, (a, hope): (&About, u8), goal: Goal, place: Tile) -> Option<Plan> {
    let theirs = whole(&a.foes);
    let ours = whole(&f.bands);
    let mut p = blank(h, goal, Method::Direct, a.spot, a.at, Reason::Growing);
    (p.subject, p.against) = (a.id, a.owner);
    p.place = place;
    let fields = desk.field(a.at);
    let ground = desk.study.ground();
    let far = ground.walk(&fields, f.at)?;
    let over = if h.overseas(f.at, a.at) { ferried(h, f.ids.len(), far) * 2 } else { 0 };
    let mut road = ground.way(&fields, f.at);
    road.reverse();
    let nerve = h.ch.nerve;
    p.doubts = vec![
        Doubt::OddsBelow { pct: nerve.saturating_sub(18) },
        Doubt::HomeUnder { companies: if h.ch.pride > 80 { 2 } else { 1 } },
        Doubt::ThirstOver { thirst: 85 },
        Doubt::Pointless,
        Doubt::After { tick: h.tick + 480 * SECOND },
    ];
    let scattered = h.bands.iter().filter(|b| f.ids.contains(&b.id)).any(|b| dist2(b.at, f.at) > 324);
    let gate = mind.wits.holdings.iter().find(|s| s.kind == SiteKind::City && s.owner == h.player).map(|s| s.at);
    let kept: Fx = at_post(h, mind, Post::Wall).iter().map(|b| points(&[*b])).sum();
    if let Some(at) = gate.filter(|_| goal == Goal::Besiege && h.skill.arts > 0 && kept > marshal::KEEPERS + Fx::ONE) {
        let far = desk.field(at.centre());
        let ground = desk.study.ground();
        let secs = travel(ground.walk(&far, f.at)?) + 30;
        p.steps.push(step(Step::Muster { at, strength: f.ids.len() as u8 }, Test::Arrived, secs));
    } else if scattered {
        p.steps.push(step(Step::Muster { at: Tile::under(f.at), strength: f.ids.len() as u8 }, Test::Arrived, 60));
    }
    let (dry, spring) = ground.thirst(&road, PACE, f.thirst);
    if h.rules.has(saladin_sim::Rules::WATER) && dry > 55
        && let Some(at) = spring.or_else(|| detour(desk, f.at, &fields, far)) {
            let way = ground.walk(&desk.study.measure(f.at, None, desk.sails, |_| 0), at).unwrap_or(far);
            p.steps.push(step(Step::Drink { at: Tile::under(at) }, Test::Arrived, travel(way) + over + 20));
        }
    match goal {
        Goal::Claim => {
            p.reason = match a.owner {
                _ if theirs > 0 => Reason::Outnumbered { ours, theirs },
                _ if a.spot == Spot::Site(SiteKind::City) && a.owner != 0 => Reason::CityBleeds,
                0 if a.spot == Spot::Site(SiteKind::City) => Reason::CityOpen,
                0 => Reason::Riches,
                _ => Reason::Undefended { subject: a.id, seen: h.tick },
            };
            p.steps.push(step(Step::Move { to: p.place }, Test::Arrived, travel(far) + over));
            if theirs > 0 || a.spot == Spot::Site(SiteKind::City) {
                p.steps.push(step(Step::Strike { at: p.place }, Test::Cleared { at: p.place }, 90));
            }
            p.steps.push(step(Step::Hold { at: p.place }, Test::Taken { site: a.id }, 100));
        }
        Goal::Besiege => {
            if !eyes::current(h, mind, a.at, if hope >= 75 { 600 } else { 240 } * SECOND) {
                let tried = mind.wits.lessons.iter().any(|l| l.goal == Goal::Learn && dist2(l.place.centre(), a.at) < 200);
                if !tried {
                    let tick = mind.wits.rivals.iter().find(|r| r.player == a.owner).map_or(0, |r| r.seen);
                    let mut q = blank(h, Goal::Learn, Method::Direct, a.spot, a.at, Reason::BlindSince { at: p.place, tick });
                    q.against = a.owner;
                    q.steps = vec![step(Step::Scout { at: p.place }, Test::Seen { at: p.place }, travel(far) + over + 40)];
                    return Some(q);
                }
            }
            let stage = stage(&ground, &fields, &road, a.at, &a.pieces);
            p.steps.push(step(Step::Move { to: Tile::under(stage) }, Test::Arrived, travel(far) + over));
            if a.keep == 0 {
                p.reason = Reason::Outnumbered { ours, theirs };
                p.steps.push(step(Step::Strike { at: p.place }, Test::Cleared { at: p.place }, 120));
                return Some(p);
            }
            // Only the nearest castles are looked at while weighing up. The one we
            // go for is looked at now, before calling it too strong.
            let way = a.way.clone().or_else(|| way_in(desk.map, &a.pieces, p.place, f.at, &f.means));
            match &way {
                Some(w) => {
                    if let Some(first) = w.blows.first() {
                        p.method = first.how;
                        p.reason = if first.kind == BuildingKind::Gatehouse { Reason::WeakGate } else { Reason::WeakWall };
                        if let Some(d) = w.decoy.filter(|_| h.sly(45) && f.horse > 0 && f.ids.len() >= 4) {
                            p.method = Method::FeintAndBreach;
                            p.steps.push(step(Step::Feint { at: Tile::under(d) }, Test::Drawn { at: Tile::under(d), companies: 1 }, 25));
                        }
                    } else {
                        p.reason = if theirs > 0 { Reason::Outnumbered { ours, theirs } } else { Reason::NoWall };
                    }
                    for b in w.blows.iter().take(3) {
                        let secs = (b.secs * 3 / 2).to_num::<u64>() + 60;
                        p.steps.push(step(Step::Breach { target: b.piece }, Test::Fallen { target: b.piece }, secs));
                    }
                    let secs = (a.hew * 3 / 2).to_num::<u64>() + 60;
                    p.steps.push(step(Step::Storm { target: a.keep }, Test::Fallen { target: a.keep }, secs));
                }
                None if (crowned(mind, a.owner) || h.ch.patience >= 90) && ours >= theirs.saturating_mul(2).max(4) => {
                    p.method = Method::Starve;
                    p.reason = Reason::TooStrong;
                    let at = Tile::under(stage);
                    p.steps.push(step(Step::Hold { at }, Test::Elapsed, INVEST));
                    p.steps.push(step(Step::Offer { target: a.keep }, Test::Fallen { target: a.keep }, 150));
                }
                None => return None,
            }
        }
        _ => {
            let split = Fx::from_num(theirs) + Fx::ONE < unseen_and_seen(h, mind, a.owner);
            p.reason = if split {
                let all = unseen_and_seen(h, mind, a.owner).round().to_num::<i32>().clamp(0, 99) as u8;
                Reason::Divided { near: theirs.max(1), far: all.saturating_sub(theirs).max(1) }
            } else {
                Reason::Outnumbered { ours, theirs: theirs.max(1) }
            };
            let coming = mind.sightings.iter().find(|s| s.id == a.id).filter(|s| {
                let home = h.seat.sub(s.at);
                s.going.x * home.x + s.going.y * home.y > Fx::ZERO && s.going.len2() > fx!("0.5")
            });
            if let Some(s) = coming.filter(|_| h.sly(40)) {
                // He is on his way to us: be somewhere on that road first.
                let home = desk.field(h.seat);
                let his: Vec<u16> = ground.way(&home, s.at);
                if let Some((lurk, watch, width)) = snare(&ground, &his, f.at, &home) {
                    p.method = Method::Ambush;
                    let before = mind.wits.rivals.iter().find(|r| r.player == a.owner).and_then(|r| r.came_by);
                    p.reason = match before.filter(|b| dist(b.centre(), watch) < 30) {
                        Some(at) => Reason::CameThisWayBefore { at },
                        None => Reason::NarrowGround { width },
                    };
                    (p.spot, p.place) = (Spot::Pass, Tile::under(watch));
                    let (at, watch) = (Tile::under(lurk), Tile::under(watch));
                    p.steps.push(step(Step::Lurk { at, watch }, Test::Drawn { at: watch, companies: 1 }, 150));
                    p.steps.push(step(Step::Strike { at: watch }, Test::Cleared { at: watch }, 90));
                    return Some(p);
                }
            }
            if h.sly(50) && f.horse > 0 && f.ids.len() >= 3 {
                p.method = Method::Flank;
            }
            p.steps.push(step(Step::Strike { at: p.place }, Test::Cleared { at: p.place }, travel(far) + over + 90));
        }
    }
    Some(p)
}

/// Whether the City wears everybody down for this player.
fn crowned(mind: &Mind, player: u64) -> bool {
    mind.wits.holdings.iter().any(|s| s.kind == SiteKind::City && s.owner == player)
}

fn unseen_and_seen(h: &Hand, mind: &Mind, player: u64) -> Fx {
    let seen: Fx = mind
        .sightings
        .iter()
        .filter(|s| s.owner == player)
        .filter_map(|s| Some(points(&[weigh(h, s)?]) * s.confidence(h.tick)))
        .sum();
    seen + unseen(h, mind, player) / 2
}

/// The last place on the road that is still out of bowshot of his walls, or where
/// the ships land when that is nearer. An open gate on the way is a trap: it
/// shuts behind whoever goes in.
fn stage(ground: &saladin_sim::planner::Ground, field: &[u16], road: &[u16], goal: V2, his: &[Memory]) -> V2 {
    let far = (STAGE * 10) as u16;
    let shot = company_def(saladin_sim::CompanyKind::Archers).range;
    let line: Vec<V2> = his
        .iter()
        .filter(|m| m.state == BuildState::Standing && matches!(m.kind, BuildingKind::Wall | BuildingKind::Palisade | BuildingKind::Gatehouse | BuildingKind::Tower | BuildingKind::GreatTower))
        .map(|m| saladin_sim::placement::centre(m.kind, m.at, m.facing))
        .collect();
    let ashore: Vec<usize> = road.iter().rev().map(|&c| usize::from(c)).take_while(|&c| c < ground.cells()).collect();
    let under = |&c: &usize| line.iter().any(|&w| dist2(w, ground.at(c)) <= shot * shot);
    let clear = ashore.iter().rposition(under).map_or(0, |i| i + 1);
    let off = ashore.iter().position(|&c| field[c] >= far).unwrap_or(ashore.len());
    ashore.get(clear.max(off)).or(ashore.last()).map_or(goal, |&c| ground.at(c))
}

/// Water that costs the least to go round by.
fn detour(desk: &mut Desk, from: V2, field: &[u16], far: Fx) -> Option<V2> {
    let ground = desk.study.ground();
    let here = desk.study.measure(from, None, false, |_| 0);
    let best = (0..ground.cells())
        .filter(|&c| here[c] != u16::MAX && field[c] != u16::MAX && ground.drink(c).is_some())
        .min_by_key(|&c| (u32::from(here[c]) + u32::from(field[c]), c))?;
    let round = Fx::from_num(u32::from(here[best]) + u32::from(field[best])) / 10;
    ground.drink(best).filter(|_| round < far * fx!("1.5"))
}

/// A hiding place beside a narrow stretch of the road he is on, that we reach
/// before he does.
fn snare(ground: &saladin_sim::planner::Ground, his: &[u16], ours: V2, home: &[u16]) -> Option<(V2, V2, u8)> {
    let (c, width) = ground.narrows(his)?;
    let watch = ground.at(c);
    let his_way = Fx::from_num(his.last().map_or(0, |&e| home[usize::from(e)]).saturating_sub(home[c])) / 10;
    let lurk = ground
        .cover_by(watch, 5, 14, |_| true)
        .unwrap_or_else(|| ground.stand_off(watch, ours, Fx::from_num(9)));
    (dist(ours, lurk) * fx!("1.3") + fx!("10") < his_way).then_some((lurk, watch, width))
}

/// Chance of holding or winning where the plan is, as things look this moment.
pub fn chance_now(h: &Hand, mind: &Mind, f: &Force, at: V2) -> u8 {
    let foes = foes_near(h, mind, at, fx!("26"), FRESH * 2);
    if foes.is_empty() {
        return 99;
    }
    let (us, them) = (power(&f.bands, &foes), power(&foes, &f.bands));
    (chance(us, them) * 100).to_num::<i32>().clamp(0, 99) as u8
}

/// Whether anybody has a post that keeps him from the host.
pub fn bound(post: Post) -> bool {
    matches!(post, Post::Scout | Post::Site | Post::Raid | Post::Refit | Post::Wall | Post::Guard | Post::Parapet | Post::Countermine | Post::Sally)
}
