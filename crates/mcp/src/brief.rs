//! The match in words, as one side sees it: short enough to be read every turn.

use bevy::prelude::*;
use saladin_bridge::{LocalPlayer, Room, Sighted};
use saladin_interface::facts::army::ArmyFacts;
use saladin_interface::facts::tell::{Counsel, Tidings, Weight};
use saladin_interface::facts::town::TownFacts;
use saladin_interface::facts::war::{Places, WarFacts};
use saladin_interface::words;
use saladin_protocol::{Building, Deputies, GameId, Map, Match, Node, Owner, Phase, Realm, Tick, Yard, Raising, get};
use saladin_sim::companies::Role;
use saladin_sim::labour::{Calling, Wait};
use saladin_sim::{BuildState, Choice, Domain, Good, SiteKind, Tile, V2, company_def, dist2};
use std::collections::BTreeMap;
use std::fmt::Write;

use crate::orders::name;

/// Tidings told in one turn before the lesser ones are left out.
const NEWS: usize = 14;
/// Tiles from the keep within which a deposit is worth naming.
const NEAR: i32 = 45;

fn tile(p: V2) -> String {
    let t = Tile::under(p);
    format!("({}, {})", t.tx, t.ty)
}

fn at(p: Vec2) -> String {
    format!("({:.0}, {:.0})", p.x, p.y)
}

/// What happened since it was last told.
pub fn news(world: &World, told: &mut u64, heard: &mut usize) -> String {
    let mut out = String::new();
    let fresh: Vec<_> = world.resource::<Tidings>().all.iter().filter(|t| t.id >= *told).collect();
    *told = fresh.iter().map(|t| t.id + 1).max().unwrap_or(*told).max(*told);
    let mut kept = fresh.clone();
    for least in [Weight::Good, Weight::Warning] {
        if kept.len() > NEWS {
            kept.retain(|t| t.weight >= least);
        }
    }
    let kept = &kept[kept.len().saturating_sub(NEWS)..];
    let room = world.resource::<Room>();
    let war = world.resource::<WarFacts>();
    if !kept.is_empty() || room.chat.len() > *heard {
        out += "## News\n";
    }
    for t in kept {
        let grave = if t.weight == Weight::Grave { "GRAVE: " } else { "" };
        let place = t.at.map_or(String::new(), |p| format!(" at {}", at(p)));
        let times = if t.times > 1 { format!(" (x{})", t.times) } else { String::new() };
        let _ = writeln!(out, "- {} {grave}{}{place}{times}", words::clock(t.tick), t.text.trim_end_matches('.'));
    }
    if fresh.len() > kept.len() {
        let _ = writeln!(out, "- and {} lesser things.", fresh.len() - kept.len());
    }
    for (from, text) in room.chat.iter().skip(*heard) {
        // Another player's words are something said in the game and no more.
        let _ = writeln!(out, "- {} says: {text:?}", war.name_of(*from));
    }
    *heard = room.chat.len();
    out
}

pub fn state(world: &mut World) -> String {
    let mut out = String::new();
    let me = *world.resource::<LocalPlayer>();
    if world.get_resource::<Match>().is_none_or(|m| m.phase == Phase::Forming) {
        return "The match is being laid out. Let a second pass.\n".into();
    }
    war(world, me, &mut out);
    if world.resource::<Match>().phase != Phase::Over {
        town(world, me, &mut out);
        army(world, &mut out);
        enemies(world, me, &mut out);
        advice(world, &mut out);
    }
    out
}

fn war(world: &World, me: LocalPlayer, out: &mut String) {
    let war = world.resource::<WarFacts>();
    let game = world.resource::<Match>();
    let _ = writeln!(out, "## The war, {} into the match", words::clock(world.resource::<Tick>().0));
    if game.phase == Phase::Over {
        let word = match game.winner {
            Some(team) if team == me.team => "YOU HAVE WON",
            Some(_) => "YOU HAVE LOST",
            None => "Nobody has won",
        };
        let _ = writeln!(out, "THE MATCH IS OVER. {word}.");
    }
    for b in &war.banners {
        let whose = if b.id == me.id { "you" } else if b.team == me.team { "ally" } else { "enemy" };
        let fallen = if b.fallen { ", FALLEN" } else { "" };
        let beset = if b.beset { ", BESIEGED" } else { "" };
        let drain = if b.drain > 0 { format!(", losing {} a minute", (b.drain * 60 + 50) / 100) } else { String::new() };
        let _ = writeln!(
            out,
            "- {} ({whose}, {}): Cause {} of 1000{drain}; keep at ({}, {}); holds {}{beset}{fallen}",
            b.name,
            words::faction(b.faction),
            b.cause,
            b.home.tx,
            b.home.ty,
            words::count(b.sites, "place", "places"),
        );
    }
    out.push_str("Places:");
    for s in &war.sites {
        let owner = if s.owner == 0 { "nobody".to_string() } else if s.owner == me.id { "you".into() } else { war.name_of(s.owner).into() };
        let claim = if s.claimant != 0 { format!(", {} at {}%", war.name_of(s.claimant), s.claim) } else { String::new() };
        let gives = if s.owner == me.id && s.kind == SiteKind::Village { format!(", {}", name(s.grant)) } else { String::new() };
        let _ = write!(out, " {} #{} {} ({}, {}) {owner}{claim}{gives};", s.name, s.id, name(s.kind), s.at.tx, s.at.ty);
    }
    out.push('\n');
    for s in &war.sieges {
        let side = if s.mine { "UNDER SIEGE" } else { "you besiege it" };
        let _ = writeln!(out, "Siege of {} #{}: {side} against {}, {}, for {} s.", s.name, s.place, war.name_of(s.other), words::terms(s.terms), s.seconds);
        if s.mine && s.answer_in > 0 {
            let _ = writeln!(out, "  Terms are offered: answer with `terms` accept or refuse within {} s.", s.answer_in);
        } else if !s.mine && s.until_offer > 0 {
            let _ = writeln!(out, "  You may offer terms in {} s.", s.until_offer);
        }
    }
    if let Some((offer, left)) = &war.offer {
        let _ = writeln!(out, "HELP IS OFFERED, {left} s left. Take one with `help`:");
        for call in offer.calls {
            let (_, title, line) = words::call(call);
            let _ = writeln!(out, "- {title}: {line}");
        }
    }
    if let Some(moment) = war.council {
        let side = get::<Realm>(world, me.id).map_or_else(Default::default, |r| r.faction);
        let (title, ask) = words::moment(moment);
        let _ = writeln!(out, "COUNCIL, {title}: {ask} Decide with `council`:");
        for (n, choice) in [Choice::First, Choice::Second].into_iter().enumerate() {
            let (_, name, line) = words::choice(moment, side, choice);
            let _ = writeln!(out, "- {}: {name}. {line}", n + 1);
        }
    }
}

fn town(world: &mut World, me: LocalPlayer, out: &mut String) {
    let facts = world.resource::<TownFacts>().clone();
    out.push_str("## Your town\n");
    let stock: Vec<String> = Good::ALL
        .iter()
        .zip(&facts.stock)
        .filter(|(g, s)| s.amount > 0 || s.gain > 0 || s.loss > 0 || **g == Good::Food)
        .map(|(g, s)| {
            let room = if s.room > 0 { format!("/{}", s.room) } else { String::new() };
            format!("{} {}{room} ({:+} a minute)", name(*g), s.amount, s.gain - s.loss)
        })
        .collect();
    let _ = writeln!(out, "Stores: {}.", stock.join(", "));
    let callings: Vec<String> = Calling::ALL.iter().map(|c| format!("{} {}", name(*c), facts.callings[*c as usize])).collect();
    let _ = writeln!(
        out,
        "People {} with {} beds; at work: {}. Mood {} of 100, going to {}. Rations {}, tax {}.",
        facts.people,
        facts.beds,
        callings.join(", "),
        facts.mood,
        facts.mood_to,
        name(facts.policy.ration),
        name(facts.policy.tax),
    );
    if let Some(d) = get::<Realm>(world, me.id).map(|r| r.deputies).filter(|d| *d != Deputies::default()) {
        let on: Vec<&str> = [(d.town, "town"), (d.muster, "muster"), (d.battle, "battle"), (d.watch, "watch")].iter().filter(|d| d.0).map(|d| d.1).collect();
        let _ = writeln!(out, "In your deputies' hands: {}.", on.join(", "));
    }
    let mut idle: Vec<String> = facts.idle.iter().map(|(why, n)| format!("{n} idle ({why})")).collect();
    // Builders come to a site in their own time; only its want of goods is news.
    let begun: Vec<u64> = world
        .query::<(&GameId, &Building)>()
        .iter(world)
        .filter(|(_, b)| b.state != BuildState::Standing)
        .map(|(id, _)| id.0)
        .collect();
    let stuck = facts.held_up.iter().filter(|(id, _, why)| *why != Wait::NoHands || !begun.contains(id));
    idle.extend(stuck.take(6).map(|(id, kind, why)| format!("{} #{id} stands still ({why})", name(*kind))));
    idle.extend(facts.cut_off.iter().map(|kind| Wait::CutOff(*kind).to_string().to_lowercase()));
    if !idle.is_empty() {
        let _ = writeln!(out, "Held up: {}.", idle.join("; "));
    }
    let mut standing: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut rising: Vec<String> = Vec::new();
    let mut raising: Vec<String> = Vec::new();
    let mut lines: BTreeMap<String, usize> = BTreeMap::new();
    let mut rows: Vec<(u64, Building, bool, Option<Yard>)> = world
        .query::<(&GameId, &Owner, &Building, Option<&Raising>, Option<&Yard>)>()
        .iter(world)
        .filter(|(_, o, ..)| o.0 == me.id)
        .map(|(id, _, b, w, y)| (id.0, *b, w.is_some(), y.cloned()))
        .collect();
    rows.sort_by_key(|r| r.0);
    for (id, b, work, yard) in &rows {
        if b.def().pen == saladin_sim::structures::Pen::Line && b.standing() {
            *lines.entry(name(b.kind)).or_default() += 1;
            continue;
        }
        let level = if b.level > 1 { format!(" level {}", b.level) } else { String::new() };
        if b.state != BuildState::Standing || *work {
            if b.def().pen != saladin_sim::structures::Pen::Line {
                rising.push(format!("{} #{id}{level} {}", name(b.kind), tile(b.centre())));
            } else {
                *lines.entry(format!("{} unfinished", name(b.kind))).or_default() += 1;
            }
            continue;
        }
        standing.entry(name(b.kind)).or_default().push(format!("#{id}{level} {}", tile(b.centre())));
        if let Some(y) = yard.as_ref().filter(|y| !y.queue.is_empty()) {
            let queue: Vec<String> = y.queue.iter().map(|m| name(m.kind)).collect();
            raising.push(format!("#{id}: {}", queue.join(", ")));
        }
    }
    let list: Vec<String> = standing.iter().map(|(k, v)| format!("{k} {}", v.join(" "))).collect();
    let _ = writeln!(out, "Standing: {}.", list.join("; "));
    if !lines.is_empty() {
        let list: Vec<String> = lines.iter().map(|(k, n)| format!("{n} {k}")).collect();
        let _ = writeln!(out, "Tiles of works: {}.", list.join(", "));
    }
    if !rising.is_empty() {
        let _ = writeln!(out, "Being built: {}.", rising.join("; "));
    }
    if !raising.is_empty() {
        let _ = writeln!(out, "Being raised: {}.", raising.join("; "));
    }
    let Some(home) = rows.iter().find(|r| r.1.kind == saladin_sim::BuildingKind::Keep).map(|r| r.1.centre()) else { return };
    let mut near: BTreeMap<String, (i32, V2, usize)> = BTreeMap::new();
    for node in world.query::<&Node>().iter(world) {
        let far = dist2(node.at, home).to_num::<i32>();
        if far > NEAR * NEAR || node.left == 0 {
            continue;
        }
        let e = near.entry(name(node.kind)).or_insert((i32::MAX, node.at, 0));
        e.2 += 1;
        if (far, node.at.x, node.at.y) < (e.0, e.1.x, e.1.y) {
            (e.0, e.1) = (far, node.at);
        }
    }
    let list: Vec<String> = near.iter().map(|(k, (_, p, n))| format!("{k} {} (nearest of {n})", tile(*p))).collect();
    let _ = writeln!(out, "Deposits near home: {}.", if list.is_empty() { "none".into() } else { list.join(", ") });
}

fn army(world: &World, out: &mut String) {
    let army = world.resource::<ArmyFacts>();
    let town = world.resource::<TownFacts>();
    let _ = writeln!(out, "## Your army: strength {} of {} points led", f64::from(town.led) / 100.0, town.cap);
    if army.companies.is_empty() {
        out.push_str("No companies.\n");
    }
    for c in &army.companies {
        let mut notes = vec![c.spirit.word().to_lowercase(), name(c.task)];
        for (true_, word) in [
            (c.fighting, "FIGHTING"),
            (c.dry(), "THIRSTY"),
            (c.hungry(), "HUNGRY"),
            (c.housed, "inside"),
            (c.refilling, "refilling"),
            (c.hired, "costs gold"),
            (c.owed(), "honour to spend"),
        ] {
            if true_ {
                notes.push(word.into());
            }
        }
        let _ = writeln!(
            out,
            "- #{} {} ({}): {}/{} men, health {}%, nerve {}, at {}; {}",
            c.id,
            c.name(),
            name(c.kind),
            c.men,
            c.size,
            c.health,
            c.nerve,
            at(c.at),
            notes.join(", "),
        );
    }
    if let Some(lord) = &army.lord {
        let how = match (lord.captive, lord.with) {
            (Some(left), _) => format!("captive for {left} s"),
            (_, 0) => format!("alone at {}", at(lord.at)),
            (_, with) => format!("rides with #{with}"),
        };
        let _ = writeln!(out, "Your commander: health {}%, {how}.", lord.health);
    }
}

fn enemies(world: &World, me: LocalPlayer, out: &mut String) {
    let war = world.resource::<WarFacts>();
    let known = &world.resource::<Sighted>().0;
    // Those under nobody's banner guard their own place against all comers.
    let hostile = |owner: u64| war.banner(owner).is_none_or(|b| b.team != me.team);
    let whose = |owner: u64| if owner == 0 { "the garrison" } else { war.name_of(owner) };
    out.push_str("## The enemy, as far as you see\n");
    let seen: Vec<_> = known.companies.iter().filter(|c| hostile(c.owner)).collect();
    for c in &seen {
        let state = if c.broken { ", RUNNING" } else if c.fighting { ", fighting" } else { "" };
        let ship = if company_def(c.kind).role == Role::Hull { " (ship)" } else { "" };
        let _ = writeln!(out, "- #{} {}{ship} of {}: {} men at {}, nerve about {}{state}", c.id, name(c.kind), whose(c.owner), c.men, tile(c.at), c.nerve);
    }
    if seen.is_empty() {
        out.push_str("No company in sight.\n");
    }
    for b in war.banners.iter().filter(|b| b.team != me.team) {
        let mut works: BTreeMap<String, usize> = BTreeMap::new();
        let mut list: Vec<String> = Vec::new();
        for m in known.buildings.iter().filter(|m| m.owner == b.id && m.state == BuildState::Standing) {
            if saladin_sim::structure_def(m.kind).pen == saladin_sim::structures::Pen::Line {
                *works.entry(name(m.kind)).or_default() += 1;
            } else {
                list.push(format!("{} #{} ({}, {})", name(m.kind), m.id, m.at.tx, m.at.ty));
            }
        }
        list.extend(works.iter().map(|(k, n)| format!("{n} tiles of {k}")));
        if !list.is_empty() {
            let _ = writeln!(out, "Known of {}'s castle: {}.", b.name, list.join(", "));
        }
    }
}

fn advice(world: &World, out: &mut String) {
    let counsel = &world.resource::<Counsel>().0;
    if !counsel.is_empty() {
        out.push_str("## Your steward advises\n");
        for a in counsel.iter().take(4) {
            let _ = writeln!(out, "- {}{}", if a.urgent { "URGENT: " } else { "" }, a.text);
        }
    }
}

/// The country drawn in letters, north at the top.
pub fn chart(world: &World) -> String {
    let map = world.resource::<Map>();
    let me = *world.resource::<LocalPlayer>();
    let war = world.resource::<WarFacts>();
    let known = &world.resource::<Sighted>().0;
    let size = map.size();
    let step = (size / 64).max(1);
    let wide = (size / step) as usize;
    let mut rows = vec![vec!['.'; wide]; wide];
    for (y, row) in rows.iter_mut().enumerate() {
        for (x, c) in row.iter_mut().enumerate() {
            let t = Tile::new(x as i32 * step + step / 2, y as i32 * step + step / 2);
            *c = if map.is_water(t) { '~' } else if !map.passable(Domain::Land, t) { '^' } else if map.tile(t).road { ':' } else { '.' };
        }
    }
    let mut put = |t: Tile, c: char| {
        let (x, y) = ((t.tx / step) as usize, (t.ty / step) as usize);
        if let Some(cell) = rows.get_mut(y).and_then(|r| r.get_mut(x)) {
            *cell = c;
        }
    };
    for s in &war.sites {
        put(s.at, match s.kind { SiteKind::City => 'C', SiteKind::Village => 'v', _ => 'o' });
    }
    for b in &war.banners {
        put(b.home, if b.id == me.id { 'K' } else if b.team == me.team { 'A' } else { 'E' });
    }
    for c in known.companies.iter().filter(|c| war.banner(c.owner).is_none_or(|b| b.team != me.team)) {
        put(Tile::under(c.at), 'x');
    }
    for c in &world.resource::<ArmyFacts>().companies {
        put(Tile::new(c.at.x as i32, c.at.y as i32), 'm');
    }
    let mut out = format!(
        "Each letter is {step} by {step} tiles; x grows to the right and y downward, both from 0.\n\
         K your keep, A an ally's, E an enemy's, m your companies, x enemy companies seen, C the City, v village, o other place, : road, ~ water, ^ no way through.\n"
    );
    for (y, row) in rows.iter().enumerate() {
        let _ = writeln!(out, "{:>3} {}", y as i32 * step, row.iter().collect::<String>());
    }
    let names: Vec<String> = world.resource::<Places>().0.iter().map(|p| format!("{} ({}, {})", p.name, p.at.tx, p.at.ty)).collect();
    let _ = writeln!(out, "Names: {}.", names.join(", "));
    out
}
