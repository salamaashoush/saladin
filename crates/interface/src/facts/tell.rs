//! Notices of what has happened, and counsel on what is about to.

use super::army::{ArmyFacts, Spirit};
use super::town::TownFacts;
use super::war::WarFacts;
use super::{Book, Gather, Me, turn, v2};
use crate::art::Icon;
use crate::state::{Cue, Happened};
use crate::theme::Side;
use crate::words;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use saladin_bridge::Notice;
use saladin_protocol::{Body, Building, Event, GameIndex, Health, Member, Owner, SignalKind, Struck, TICKS_PER_SECOND, Tick};
use saladin_sim::mood::WELCOMING;
use saladin_sim::market::worth;
use saladin_sim::structures::price_at;
use saladin_sim::labour::Wait;
use saladin_sim::{BuildingKind, Good, SiteKind, company_def, structure_def};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Weight {
    /// Good to know.
    Word,
    Good,
    /// Something of ours is in danger.
    Warning,
    /// The match turns on it.
    Grave,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tiding {
    pub id: u64,
    pub icon: Icon,
    pub text: String,
    pub weight: Weight,
    pub at: Option<Vec2>,
    pub tick: u64,
    /// Seconds of the wall clock when it was told.
    pub told: f32,
    /// How many alike were folded into this one.
    pub times: u32,
}

/// What has been told, newest last, and what still hangs on screen.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Tidings {
    pub all: VecDeque<Tiding>,
    pub hanging: Vec<u64>,
    /// Marks the minimap still shows: where, since when, how grave.
    pub pings: Vec<(Vec2, f32, Weight)>,
    next: u64,
}

const KEPT: usize = 200;
const HANGING: usize = 5;
/// Two of a kind this near each other in time and place are one.
const FOLD_SECS: f32 = 20.;
const FOLD_TILES: f32 = 26.;

impl Weight {
    pub fn hangs(self) -> f32 {
        match self {
            Weight::Word | Weight::Good => 7.,
            Weight::Warning => 11.,
            Weight::Grave => 16.,
        }
    }

    fn cue(self) -> Cue {
        match self {
            Weight::Word | Weight::Good => Cue::Tidings,
            Weight::Warning => Cue::Alarm,
            Weight::Grave => Cue::Grave,
        }
    }
}

impl Tidings {
    /// True when it was new, and not one more of something already told.
    pub fn tell(&mut self, icon: Icon, text: String, weight: Weight, at: Option<Vec2>, tick: u64, now: f32) -> bool {
        let near = |a: Option<Vec2>| match (a, at) {
            (Some(a), Some(b)) => a.distance(b) < FOLD_TILES,
            (None, None) => true,
            _ => false,
        };
        if let Some(t) = self.all.iter_mut().rev().take(12).find(|t| t.text == text && now - t.told < FOLD_SECS && near(t.at)) {
            t.times += 1;
            t.at = at.or(t.at);
            return false;
        }
        let id = self.next;
        self.next += 1;
        if let Some(at) = at {
            self.pings.push((at, now, weight));
        }
        self.all.push_back(Tiding { id, icon, text, weight, at, tick, told: now, times: 1 });
        if self.all.len() > KEPT {
            self.all.pop_front();
        }
        self.hanging.push(id);
        if self.hanging.len() > HANGING {
            // The least of the older ones gives way, never the newest.
            let least = (0..self.hanging.len() - 1).min_by_key(|&i| self.get(self.hanging[i]).map(|t| t.weight)).unwrap_or(0);
            self.hanging.remove(least);
        }
        true
    }

    pub fn get(&self, id: u64) -> Option<&Tiding> {
        self.all.iter().find(|t| t.id == id)
    }

    /// The last thing that was somewhere, for the key that goes there.
    pub fn last_place(&self) -> Option<Vec2> {
        self.all.iter().rev().filter(|t| t.weight >= Weight::Warning).find_map(|t| t.at).or_else(|| self.all.iter().rev().find_map(|t| t.at))
    }

    fn settle(&mut self, now: f32) -> bool {
        let done = |t: &Tiding| now - t.told > t.weight.hangs();
        let gone: Vec<u64> = self.hanging.iter().copied().filter(|&id| self.get(id).is_none_or(done)).collect();
        let faded = self.pings.iter().any(|(_, since, _)| now - since > PING_SECS);
        if gone.is_empty() && !faded {
            return false;
        }
        self.hanging.retain(|id| !gone.contains(id));
        self.pings.retain(|(_, since, _)| now - since <= PING_SECS);
        true
    }
}

pub const PING_SECS: f32 = 6.;

#[derive(bevy::ecs::system::SystemParam)]
struct Rows<'w, 's> {
    index: Res<'w, GameIndex>,
    owners: Query<'w, 's, &'static Owner>,
    pieces: Query<'w, 's, &'static Building>,
    bodies: Query<'w, 's, &'static Body>,
    men: Query<'w, 's, (&'static Member, &'static Body)>,
}

impl Rows<'_, '_> {
    fn owner(&self, id: u64) -> u64 {
        self.index.get(id).and_then(|e| self.owners.get(e).ok()).map_or(0, |o| o.0)
    }

    fn piece(&self, id: u64) -> Option<&Building> {
        self.pieces.get(self.index.get(id)?).ok()
    }

    fn at(&self, id: u64) -> Option<Vec2> {
        if let Some(b) = self.piece(id) {
            return Some(v2(b.centre()));
        }
        if let Some(b) = self.index.get(id).and_then(|e| self.bodies.get(e).ok()) {
            return Some(v2(b.pos));
        }
        self.men.iter().find(|(m, _)| m.0 == id).map(|(_, b)| v2(b.pos))
    }
}

/// Put one event into words, for those it concerns.
fn word(e: Event, me: &Me, war: &WarFacts, army: &ArmyFacts, rows: &Rows) -> Option<(Icon, String, Weight, Option<Vec2>)> {
    use Weight::{Good as Fair, Grave, Warning, Word};
    let name = |id: u64| war.name_of(id).to_string();
    let side = |id: u64| war.banner(id).map_or(Side::Nobody, |b| b.side);
    let mine = |company: u64| army.get(company).map(|c| (c.name(), Some(c.at)));
    Some(match e {
        Event::Shot { .. } | Event::Fell { .. } | Event::Thrown { .. } | Event::Raised { .. } => return None,
        Event::Broke { company } => {
            let (n, at) = mine(company)?;
            (Icon::Broken, format!("{n} broke and ran."), Warning, at)
        }
        Event::Rallied { company } => {
            let (n, at) = mine(company)?;
            (Icon::Rally, format!("{n} rallied."), Fair, at)
        }
        Event::Shattered { company } => {
            let (n, at) = mine(company)?;
            (Icon::Skull, format!("{n} are no more."), Grave, at)
        }
        Event::CommanderDown { player, by } => {
            let at = (player == me.id).then(|| army.lord.map(|l| l.at)).flatten();
            match side(player) {
                Side::Mine => (Icon::Captive, format!("{} has taken you captive.", name(by)), Grave, at),
                Side::Ally => (Icon::Captive, format!("{} was taken captive.", name(player)), Warning, at),
                _ => (Icon::Captive, format!("{} was taken captive by {}.", name(player), name(by)), Fair, at),
            }
        }
        Event::Finished { building } => {
            let b = rows.piece(building).filter(|_| rows.owner(building) == me.id)?;
            if b.def().size == (1, 1) {
                return None;
            }
            (Icon::Hammer, format!("{} finished.", words::building_name(b.kind, me.faction)), Word, Some(v2(b.centre())))
        }
        Event::Razed { building, owner } => {
            let at = rows.at(building);
            match side(owner) {
                Side::Mine => (Icon::Demolish, "One of your buildings has fallen.".into(), Grave, at),
                Side::Ally => (Icon::Demolish, format!("{} lost a building.", name(owner)), Word, at),
                _ => return None,
            }
        }
        Event::Undermined { building, by } => match side(rows.owner(building)) {
            Side::Mine => (Icon::Sap, "Digging is heard under your wall. Bring men to it, inside, to dig against them.".into(), Grave, rows.at(building)),
            Side::Ally => (Icon::Sap, format!("{} is digging under {}'s wall.", name(by), name(rows.owner(building))), Warning, rows.at(building)),
            _ => return None,
        },
        Event::DoorsTried { place, by } => match side(rows.owner(place)) {
            Side::Mine => (Icon::Ram, format!("{} is at the doors of your Keep. Get men to it.", name(by)), Grave, rows.at(place)),
            Side::Ally => (Icon::Ram, format!("{} is storming {}'s Keep.", name(by), name(rows.owner(place))), Warning, rows.at(place)),
            _ if by == me.id => (Icon::Ram, "Your men are at the doors of the Keep.".into(), Word, rows.at(place)),
            _ => return None,
        },
        Event::Stormed { place, from, by } => match (side(by), side(from)) {
            (Side::Mine, _) => (Icon::Seat, format!("{}'s Keep is yours.", name(from)), Fair, rows.at(place)),
            (_, Side::Mine) => (Icon::Seat, format!("{} has stormed your Keep.", name(by)), Grave, rows.at(place)),
            _ => (Icon::Seat, format!("{} has stormed {}'s Keep.", name(by), name(from)), Warning, rows.at(place)),
        },
        Event::Rammed { ship, by, .. } => match mine(ship) {
            Some((n, at)) => (Icon::Galley, format!("{n} has been rammed."), Warning, at),
            None => {
                let (n, at) = mine(by)?;
                (Icon::Galley, format!("{n} drives her ram home."), Word, at)
            }
        },
        Event::ShipTaken { ship, from, by, at } => {
            let what = army.get(ship).map_or("a ship".to_string(), |c| c.name());
            match (side(by), side(from)) {
                (Side::Mine, _) => (Icon::Galley, format!("Boarded and taken from {}: {what}.", name(from)), Fair, Some(v2(at))),
                (_, Side::Mine) => (Icon::Galley, format!("{} has boarded and taken one of your ships.", name(by)), Grave, Some(v2(at))),
                (_, Side::Ally) => (Icon::Galley, format!("{} lost a ship to {}.", name(from), name(by)), Word, Some(v2(at))),
                _ => return None,
            }
        }
        Event::HarbourShut { harbour, by } => match (side(rows.owner(harbour)), side(by)) {
            (Side::Mine, _) => (Icon::Galley, format!("{} lies off your harbour and has shut it.", name(by)), Grave, rows.at(harbour)),
            (_, Side::Mine) => (Icon::Galley, format!("Your ships have shut {}'s harbour.", name(rows.owner(harbour))), Fair, rows.at(harbour)),
            _ => return None,
        },
        Event::SiteTaken { site, by } => {
            let s = war.site(site)?;
            let (icon, ..) = words::site(s.kind);
            let at = Some(Vec2::new(s.at.tx as f32, s.at.ty as f32));
            let city = s.kind == SiteKind::City;
            match side(by) {
                Side::Mine => (icon, format!("{} is yours.", s.name), Fair, at),
                Side::Ally => (icon, format!("{} holds {}.", name(by), s.name), Fair, at),
                _ if city => (icon, format!("{} has taken {}. Your Cause is draining.", name(by), s.name), Grave, at),
                _ if s.owner == me.id => (icon, format!("{} took {} from you.", name(by), s.name), Warning, at),
                _ => (icon, format!("{} holds {}.", name(by), s.name), Word, at),
            }
        }
        Event::TermsOffered { place, by } => match (by == me.id, rows.owner(place) == me.id) {
            (_, true) => (Icon::WhiteFlag, format!("{} offers terms.", name(by)), Grave, rows.at(place)),
            (true, _) => (Icon::WhiteFlag, "Your terms are carried in.".into(), Word, rows.at(place)),
            _ => return None,
        },
        Event::TermsAnswered { place, accepted } => {
            let siege = war.sieges.iter().find(|s| s.place == place)?;
            let text = match (siege.mine, accepted) {
                (true, true) => "You march out with your arms.",
                (true, false) => "You refused the terms.",
                (false, true) => "They accept your terms and march out.",
                (false, false) => "They refuse your terms.",
            };
            (Icon::WhiteFlag, text.into(), Word, Some(siege.at))
        }
        Event::CallOffered { player } if player == me.id => (Icon::Horn, "Help is offered. Choose within 45 seconds.".into(), Grave, None),
        Event::CallOffered { .. } => return None,
        Event::Signal { from, at, kind } => {
            if !matches!(side(from), Side::Mine | Side::Ally) {
                return None;
            }
            let (icon, text) = words::signal(kind);
            let weight = if kind == SignalKind::Help { Warning } else { Word };
            (icon, format!("{}: {text}.", name(from)), weight, Some(v2(at)))
        }
        Event::Gift { from, to, good, amount } => {
            let what = format!("{amount} {}", words::good(good).to_lowercase());
            if to == me.id {
                (words::good_icon(good), format!("{} sent you {what}.", name(from)), Fair, None)
            } else if from == me.id {
                (words::good_icon(good), format!("{what} reached {}.", name(to)), Word, None)
            } else {
                return None;
            }
        }
        Event::Beset { player, on } => {
            let at = war.banner(player).map(|b| v2(b.home.centre()));
            match (side(player), on) {
                (Side::Mine, true) => (Icon::Castle, "You are besieged. Your Cause drains until their host is driven off.".into(), Grave, at),
                (Side::Mine, false) => (Icon::Castle, "The siege is lifted.".into(), Fair, at),
                (Side::Ally, true) => (Icon::Castle, format!("{} is besieged and needs help.", name(player)), Warning, at),
                (_, true) => (Icon::Castle, format!("{} is besieged. Their Cause drains, and the City does them no good.", name(player)), Fair, at),
                (_, false) => (Icon::Castle, format!("The siege of {} is lifted.", name(player)), Word, at),
            }
        }
        Event::Hallowed { building, owner, stage } => {
            let at = rows.at(building);
            let faction = war.banner(owner).map_or(me.faction, |b| b.faction);
            let work = saladin_sim::structures::great_name(faction);
            let done = usize::from(stage) == saladin_sim::structures::GREAT_CAUSE.len();
            let how = if done { "is finished" } else { "has risen another stage" };
            match side(owner) {
                Side::Mine if done => (Icon::Crown, format!("Your {work} {how}. Every enemy's Cause drains while it stands."), Fair, at),
                Side::Mine => (Icon::Crown, format!("Your {work} {how}. The Cause gains."), Fair, at),
                Side::Ally => (Icon::Crown, format!("The {work} of {} {how}.", name(owner)), Fair, at),
                _ if done => (Icon::Crown, format!("The {work} of {} {how}. Your Cause drains until it falls.", name(owner)), Grave, at),
                _ => (Icon::Crown, format!("The {work} of {} {how}. Their Cause gains.", name(owner)), Warning, at),
            }
        }
        Event::RealmFell { player } => match side(player) {
            Side::Mine => (Icon::Skull, "Your host dissolves.".into(), Grave, None),
            Side::Ally => (Icon::Skull, format!("{} has fallen.", name(player)), Grave, None),
            _ => (Icon::Crown, format!("{} has fallen.", name(player)), Fair, None),
        },
        Event::SiteThreatened { site, by } => {
            let s = war.site(site)?;
            let at = Some(Vec2::new(s.at.tx as f32, s.at.ty as f32));
            let (icon, ..) = words::site(s.kind);
            match side(s.owner) {
                Side::Mine => (icon, format!("{} is taking {} from you.", name(by), s.name), Warning, at),
                Side::Ally => (icon, format!("{} is taking {} from {}.", name(by), s.name, name(s.owner)), Warning, at),
                _ if s.kind == SiteKind::City && side(by) != Side::Mine => (icon, format!("{} stands in {}.", name(by), s.name), Warning, at),
                _ => return None,
            }
        }
        // Drivers set out every minute and a half, and that is no news.
        Event::CaravanSent { .. } => return None,
        Event::CaravanHome { owner, gold } if owner == me.id => (Icon::Caravan, format!("A caravan came in with {gold} gold."), Word, None),
        Event::CaravanHome { .. } => return None,
        Event::CaravanTaken { owner, by, gold, at } => match (side(owner), by == me.id) {
            (Side::Mine, _) => (Icon::Caravan, format!("{} has robbed your caravan.", name(by)), Warning, Some(v2(at))),
            (_, true) => (Icon::Caravan, format!("You took a caravan and its {gold} gold."), Fair, Some(v2(at))),
            _ => return None,
        },
        Event::CouncilOpen { player } if player == me.id => (Icon::Council, "Your council is met. A choice is yours to make.".into(), Fair, None),
        Event::CouncilOpen { .. } => return None,
        Event::CallTaken { player, call } => {
            let (icon, what, _) = words::call(call);
            match side(player) {
                Side::Mine => (icon, format!("{what}: your call is answered."), Fair, None),
                Side::Ally => (icon, format!("{} is sent help: {what}.", name(player)), Word, None),
                _ => return None,
            }
        }
        Event::CommanderMarked { player, .. } => match side(player) {
            Side::Mine => (Icon::Skull, "The Fida'is are coming for you. Keep two companies close.".into(), Grave, army.lord.map(|l| l.at)),
            Side::Ally => (Icon::Skull, format!("The Fida'is are coming for {}.", name(player)), Warning, None),
            _ => return None,
        },
        Event::CommanderHome { player, ransom } => {
            let text = match (side(player), ransom) {
                (Side::Mine, 0) => "You are set free, and back at your seat.".into(),
                (Side::Mine, gold) => format!("You are bought back for {gold} gold."),
                (Side::Ally, _) => format!("{} is free again.", name(player)),
                _ => return None,
            };
            (Icon::Commander, text, Fair, None)
        }
        Event::CityHailed { player } => match side(player) {
            Side::Mine => (Icon::City, "Three minutes in the City. The Cause gains 60.".into(), Fair, None),
            Side::Ally => (Icon::City, format!("{} is hailed as lord of the City.", name(player)), Fair, None),
            _ => (Icon::City, format!("{} is hailed as lord of the City. Their Cause gains 60.", name(player)), Warning, None),
        },
        Event::KeepHailed { player, from } => {
            let gain = saladin_sim::cause::HAIL_KEEP / 10;
            match side(player) {
                Side::Mine => (Icon::City, format!("The Cause gains {gain}, and a third of {}'s stores are yours.", name(from)), Fair, None),
                Side::Ally => (Icon::City, format!("{} is praised for {}'s Keep.", name(player), name(from)), Fair, None),
                _ => (Icon::City, format!("The Cause of {} gains {gain} for {}'s Keep.", name(player), name(from)), Warning, None),
            }
        }
        Event::SeatMoved { player, at } => match side(player) {
            Side::Mine => (Icon::Seat, "You rule from here now.".into(), Grave, Some(v2(at))),
            _ => (Icon::Seat, format!("{} has lost the Keep and rules from elsewhere.", name(player)), Word, None),
        },
        Event::NoWay { company } => {
            let (n, at) = mine(company)?;
            (Icon::Road, format!("{n} can find no way there."), Warning, at)
        }
        Event::Unpaid { player, company } if player == me.id => {
            let (n, at) = mine(company)?;
            (Icon::Gold, format!("No gold for their pay: men of {n} go home."), Grave, at)
        }
        Event::Unpaid { .. } => return None,
        Event::Starves { player } => match side(player) {
            Side::Mine => (Icon::Hunger, "There is no bread, and your people starve.".into(), Grave, None),
            _ if war.sieges.iter().any(|s| !s.mine && s.other == player) => (Icon::Hunger, format!("The people of {} starve.", name(player)), Fair, None),
            _ => return None,
        },
        Event::Stewarded { player } => (Icon::Net, format!("A steward minds the realm of {}.", name(player)), Word, None),
        Event::Returned { player } => (Icon::Net, format!("{} is back.", name(player)), Fair, None),
    })
}

#[derive(bevy::ecs::system::SystemParam)]
struct Known<'w> {
    me: Res<'w, Me>,
    war: Res<'w, WarFacts>,
    army: Res<'w, ArmyFacts>,
    town: Res<'w, TownFacts>,
    tick: Res<'w, Tick>,
    time: Res<'w, Time<Real>>,
}

fn hear(
    known: Known,
    rows: Rows,
    mut happened: MessageReader<Happened>,
    mut notices: MessageReader<Notice>,
    mut told: ResMut<Tidings>,
    mut cues: MessageWriter<Cue>,
) {
    let now = known.time.elapsed_secs();
    for h in happened.read() {
        if let Some((icon, text, weight, at)) = word(h.event, &known.me, &known.war, &known.army, &rows)
            && told.tell(icon, text, weight, at, h.tick, now)
        {
            cues.write(if matches!(h.event, Event::CallOffered { .. }) { Cue::Summons } else { weight.cue() });
        }
    }
    for n in notices.read() {
        let (icon, text, at) = match n {
            Notice::Refused { why, at } => (Icon::Close, format!("{why}."), at.map(v2)),
            Notice::Saved => (Icon::Check, "The match is saved.".into(), None),
            Notice::Said(s) => (Icon::Bell, s.clone(), None),
        };
        let refused = matches!(n, Notice::Refused { .. });
        // A refusal belongs beside the pointer, not on the map.
        if told.tell(icon, text, Weight::Word, if refused { None } else { at }, known.tick.0, now) || refused {
            cues.write(if refused { Cue::Refuse } else { Cue::Tidings });
        }
    }
    if told.bypass_change_detection().settle(now) {
        told.set_changed();
    }
}

/// The sim tells nobody that a wall is being hit, so the interface looks.
fn look_out(
    known: Known,
    struck: Query<(&Owner, &Building, &Struck, &Health), Changed<Struck>>,
    mut health: Local<HashMap<u64, i32>>,
    mut told: ResMut<Tidings>,
    mut cues: MessageWriter<Cue>,
) {
    let now = known.time.elapsed_secs();
    let mut warn = |icon, text, weight: Weight, at| {
        if told.tell(icon, text, weight, Some(at), known.tick.0, now) {
            cues.write(weight.cue());
        }
    };
    for (_, b, ..) in struck.iter().filter(|(o, ..)| o.0 == known.me.id) {
        let keep = b.kind == BuildingKind::Keep;
        let line = b.def().size == (1, 1);
        let what = if line { "wall" } else { words::building_name(b.kind, known.me.faction) };
        warn(Icon::Bell, format!("Your {what} is under attack."), if keep { Weight::Grave } else { Weight::Warning }, v2(b.centre()));
    }
    let fighting: Vec<&super::army::CompanyFact> = known.army.companies.iter().filter(|c| c.fighting).collect();
    for c in &fighting {
        if health.insert(c.id, c.health).is_none() {
            warn(Icon::Attack, format!("{} are fighting.", c.name()), Weight::Warning, c.at);
        }
    }
    // The lord is kept under zero.
    health.retain(|id, _| *id == 0 || fighting.iter().any(|c| c.id == *id));
    if let Some(l) = known.army.lord {
        let was = health.get(&0).copied().unwrap_or(100);
        if l.captive.is_none() && l.health < was && l.health < 70 {
            warn(Icon::Commander, "You are in danger.".into(), Weight::Grave, l.at);
        }
        health.insert(0, l.health);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Advice {
    pub icon: Icon,
    pub text: String,
    pub deep: &'static str,
    pub at: Option<Vec2>,
    pub urgent: bool,
}

/// Three lines at most, the most pressing first.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Counsel(pub Vec<Advice>);

/// What the stores, the houses and the purse ask for.
fn household(town: &TownFacts, say: &mut impl FnMut(i32, Icon, String, &'static str, Option<Vec2>)) {
    if town.famine >= 20 {
        say(96, Icon::Hunger, "Your people starve.".into(), "Each minute without bread costs ten more mood, and under 25 they leave. After two minutes your soldiers slip away as well. Buy Food at a Market, reap, fish, or break the siege.", None);
    } else if let Some(left) = town.stock[Good::Food as usize].lasts().filter(|&t| t < 300) {
        say(if left < 90 { 85 } else { 60 }, Icon::Food, format!("Your bread runs out in {}.", words::clock(left as u64 * TICKS_PER_SECOND)), "A Mill and a Bakery make two loaves of every grain. Half rations stretch what is left and cost mood.", None);
    }
    if town.people > 0 && town.beds > 0 && town.people >= town.beds {
        say(50, Icon::House, "No room for new settlers.".into(), "Settlers walk in by themselves while the mood is 50 or better and a bed is free. A House holds six.", None);
    }
    if town.people > 0 && town.mood_to < WELCOMING {
        say(55, Icon::MoodLow, "The town grows restless.".into(), "Under 50 nobody new comes. Under 25 people leave. Rations and tax pull hardest.", None);
    }
    if town.people == 0 {
        return;
    }
    if town.waiting() >= 2
        && let Some(kind) = town.cut_off.first()
    {
        say(56, Icon::Gate, format!("{}.", Wait::CutOff(*kind)), "A wall, a ditch or water stands between. Set a gate in the wall, tear a piece down, or build a Store on the far side.", None);
    }
    let stock = |good: Good| town.stock[good as usize];
    if town.hired > 0
        && let Some(left) = stock(Good::Gold).lasts().filter(|&t| t < 120)
    {
        say(72, Icon::Gold, format!("The gold for their pay runs out in {}.", words::clock(left as u64 * TICKS_PER_SECOND)), "Companies beyond what your Keep can lead serve for gold. Raise the Keep, sell what lies in plenty, or send some home.", None);
    }
    let brims = |good: &Good| *good != Good::Gold && stock(*good).room > 0 && stock(*good).amount * 10 >= stock(*good).room * 9;
    if let Some(good) = Good::ALL.iter().copied().filter(brims).max_by_key(|g| worth(*g) * stock(*g).amount) {
        let heap = words::good(good).to_lowercase();
        if town.has(BuildingKind::Market) {
            say(48, words::good_icon(good), format!("Your stores brim with {heap}. Sell some."), "What does not fit is lost work. A Market turns it into gold, and gold raises horse, archers and pay.", None);
        } else {
            say(48, words::good_icon(good), format!("Your stores brim with {heap}. Build a Market."), "What does not fit is lost work. A Market turns it into gold, and gold raises horse, archers and pay.", None);
        }
    }
    let next = town.keep + 1;
    if town.led >= town.cap * 90 && next <= structure_def(BuildingKind::Keep).levels && town.goods().covers(&price_at(BuildingKind::Keep, next)) {
        say(46, Icon::Seat, "Raise the Keep: your host is as large as it can lead.".into(), "Each level leads more companies without pay, and lets better works be built.", None);
    }
}

fn advise(known: Known, mut counsel: ResMut<Counsel>) {
    let (war, army, town, me) = (&known.war, &known.army, &known.town, &known.me);
    let mut out: Vec<(i32, Advice)> = Vec::new();
    let mut say = |rank: i32, icon, text: String, deep, at| {
        out.push((rank, Advice { icon, text, deep, at, urgent: rank >= 70 }));
    };
    for s in war.sieges.iter().filter(|s| s.mine) {
        say(95, Icon::Ram, format!("{} is cut off.", s.name), "A place cut off draws no supplies. Break the ring, or take terms before the garrison is spent.", Some(s.at));
    }
    for c in &army.companies {
        // Out of the fight its nerve comes back by itself.
        if c.spirit == Spirit::Wavering && c.fighting {
            say(90, Icon::Nerve, format!("{} are about to break.", c.name()), "Withdraw them before they run. Two withdrawals cost less than one flight.", Some(c.at));
        } else if c.thirst >= 40 && c.thirst < 100 && company_def(c.kind).men > 1 {
            say(if c.dry() { 80 } else { 45 }, Icon::Thirst, format!("{} will be parched in {} s.", c.name(), (100 - c.thirst)), "Parched men lose heart and eat twice as much. Bring them to a river, a well you hold, a Camp or home.", Some(c.at));
        } else if c.hungry() {
            say(75, Icon::Hunger, format!("{} are on short rations.", c.name()), "They draw on your stores, and more the further they are. Plant a Camp or bring food home.", Some(c.at));
        }
    }
    household(town, &mut say);
    let waiting = town.waiting();
    if waiting >= 3 {
        say(40, Icon::People, format!("{} stand idle.", words::count(waiting, "settler", "settlers")), "Press the idle key to see them. The town panel says why they wait.", None);
    }
    for s in war.sites.iter().filter(|s| s.owner == me.id) {
        let here = Vec2::new(s.at.tx as f32, s.at.ty as f32);
        if !s.linked {
            say(58, Icon::Link, format!("{} is cut off from your seat.", s.name), "A place pays only while a chain of your places, 70 tiles a link at most, joins it to the Keep. A Harbour joins what lies over the water.", Some(here));
        } else if matches!(s.kind, SiteKind::Khan | SiteKind::City) && !army.companies.iter().any(|c| c.at.distance(here) < 14.) {
            say(if s.kind == SiteKind::City { 65 } else { 35 }, words::site(s.kind).0, format!("{} is unguarded.", s.name), "Any company that stands there unopposed for 30 seconds takes it.", Some(here));
        }
    }
    if let Some(city) = war.city()
        && city.owner == 0
        && war.seconds > 360
    {
        say(42, Icon::City, format!("{} belongs to nobody.", city.name), "From minute 8 its holder drains every enemy. From minute 10, an empty City drains everybody.", Some(Vec2::new(city.at.tx as f32, city.at.ty as f32)));
    }
    if war.seconds < 600
        && let Some(v) = war.sites.iter().filter(|s| s.kind == SiteKind::Village && s.owner == 0).min_by_key(|s| {
            let home = army.lord.map_or(Vec2::ZERO, |l| l.at);
            home.distance_squared(Vec2::new(s.at.tx as f32, s.at.ty as f32)) as i32
        })
        && !war.sites.iter().any(|s| s.owner == me.id)
    {
        say(30, Icon::Village, format!("Ride to {}. Holding it feeds you.", v.name), "Stand a company beside it for 20 seconds. Then choose its grant.", Some(Vec2::new(v.at.tx as f32, v.at.ty as f32)));
    }
    out.sort_by_key(|(rank, _)| -rank);
    out.dedup_by(|a, b| a.1.icon == b.1.icon && a.1.icon != Icon::Nerve);
    counsel.set_if_neq(Counsel(out.into_iter().take(3).map(|(_, a)| a).collect()));
}

fn forget(mut told: ResMut<Tidings>, mut counsel: ResMut<Counsel>) {
    *told = Tidings::default();
    *counsel = Counsel::default();
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Tidings>()
        .init_resource::<Counsel>()
        .add_message::<Cue>()
        .add_systems(OnEnter(saladin_bridge::Screen::Loading), forget)
        .add_systems(
            Update,
            (look_out.run_if(turn(Book::Alarms)), hear, advise.run_if(turn(Book::Counsel)))
                .chain()
                .in_set(Gather)
                .after(super::town::TownSet),
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::army::LordFact;
    use saladin_sim::NodeKind;

    #[test]
    fn the_same_alarm_is_told_once_and_a_grave_one_is_never_pushed_off() {
        let mut t = Tidings::default();
        let here = Some(Vec2::new(40., 40.));
        assert!(t.tell(Icon::Bell, "Your wall is under attack.".into(), Weight::Warning, here, 0, 0.));
        assert!(!t.tell(Icon::Bell, "Your wall is under attack.".into(), Weight::Warning, Some(Vec2::new(45., 41.)), 9, 3.));
        assert!(t.tell(Icon::Bell, "Your wall is under attack.".into(), Weight::Warning, Some(Vec2::new(200., 40.)), 9, 3.), "another front is news");
        assert_eq!(t.get(0).unwrap().times, 2);
        assert!(t.tell(Icon::Skull, "The Keep".into(), Weight::Grave, None, 9, 3.));
        for i in 0..9 {
            t.tell(Icon::Hammer, format!("House {i}"), Weight::Word, None, 9, 3.);
        }
        assert_eq!(t.hanging.len(), 5);
        assert!(t.hanging.contains(&2), "{:?}", t.hanging);
        assert_eq!(t.last_place(), Some(Vec2::new(200., 40.)));
        assert!(t.settle(100.));
        assert!(t.hanging.is_empty() && t.pings.is_empty());
    }

    #[test]
    fn full_stores_and_an_empty_purse_are_spoken_of() {
        let mut town = TownFacts { people: 20, beds: 30, mood: 55, mood_to: 55, keep: 1, cap: 4, standing: vec![0; BuildingKind::ALL.len()], ..default() };
        town.stock = town.stock.map(|_| super::super::town::Stock { amount: 100, room: 700, gain: 5, loss: 0 });
        let said = |town: &TownFacts| {
            let mut out = Vec::new();
            household(town, &mut |_, _, text: String, _, _| out.push(text));
            out.join(" ")
        };
        assert_eq!(said(&town), "");
        (town.idle, town.cut_off) = (vec![(Wait::NoPlace, 1)], vec![NodeKind::Timber]);
        assert_eq!(said(&town), "", "one idler is no news");
        town.idle = vec![(Wait::NoPlace, 4)];
        assert_eq!(said(&town), "The way to the timber is shut or too long.");
        town.stock[Good::Wood as usize] = super::super::town::Stock { amount: 3, room: 700, gain: 0, loss: 0 };
        assert!(crate::facts::town::why_short(Good::Wood, &town).unwrap().contains("Open a gate"));
        town.stock[Good::Wood as usize] = town.stock[Good::Stone as usize];
        town.cut_off.clear();
        town.idle.clear();
        town.stock[Good::Wood as usize].amount = 690;
        assert!(said(&town).contains("wood. Build a Market"), "{}", said(&town));
        town.standing[BuildingKind::Market as usize] = 1;
        assert!(said(&town).contains("wood. Sell some"));
        town.stock[Good::Stone as usize].amount = 700;
        town.led = 390;
        assert!(said(&town).contains("Raise the Keep"));
        (town.hired, town.stock[Good::Gold as usize]) = (50, super::super::town::Stock { amount: 10, room: 0, gain: 0, loss: 20 });
        assert!(said(&town).contains("pay runs out in 0:30"), "{}", said(&town));
    }

    #[test]
    fn a_wounded_lord_is_called_in_danger_only_when_he_is_hurt_again() {
        let mut app = App::new();
        app.init_resource::<Me>().init_resource::<WarFacts>().init_resource::<ArmyFacts>().init_resource::<TownFacts>();
        app.init_resource::<Tick>().init_resource::<Time<Real>>().init_resource::<Tidings>().add_message::<Cue>();
        app.add_systems(Update, look_out);
        let mut called = |health: i32| {
            app.world_mut().resource_mut::<ArmyFacts>().lord = Some(LordFact { id: 9, health, with: 0, captive: None, at: Vec2::ZERO });
            app.update();
            app.world().resource::<Tidings>().all.iter().map(|t| t.times).sum::<u32>()
        };
        assert_eq!([60, 60, 60, 60].map(&mut called), [1; 4], "an old wound is no news");
        assert_eq!([59, 59, 80, 80, 61].map(called), [2, 2, 2, 2, 3]);
    }
}
