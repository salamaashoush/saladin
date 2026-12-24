//! What the match looked like as it went, for the story told afterwards.

use super::army::ArmyFacts;
use super::war::WarFacts;
use super::{Book, Gather, Me, turn, v2};
use crate::state::Happened;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use saladin_bridge::Sighted;
use saladin_protocol::{
    Body, Building, Cause, Company, Event, GameId, Member, Owner, Realm, Settler, Soldier, Struck, TICKS_PER_SECOND, Tick, Treasury,
    Works,
};
use saladin_sim::companies::strength_of;
use saladin_sim::structures::{Pen, joins_walls};
use saladin_sim::{BuildState, BuildingKind, CompanyKind, Fx, Good, Tile, V2};

pub const EVERY: u64 = 10 * TICKS_PER_SECOND;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sample {
    pub cause: i32,
    /// Hundredths.
    pub strength: i32,
    pub people: i32,
    pub food: i32,
    pub gold: i32,
}

/// A company as it stood when last seen, so that it can be named after its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Remembered {
    pub owner: u64,
    pub kind: CompanyKind,
    pub number: u16,
    pub kills: u16,
    pub honours: u8,
    pub gone: Option<u64>,
    /// Where it was last seen by the player.
    pub at: Option<Vec2>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Told(Event),
    /// A piece of `of`'s defences was brought down.
    Breached { of: u64, kind: BuildingKind },
    /// Men of `by` stood on the walls of `of`.
    Climbed { by: u64, of: u64 },
    /// Men of `by` came through to the Keep of `of`.
    Entered { by: u64, of: u64 },
}

/// One thing that happened, as the story may tell it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deed {
    pub tick: u64,
    pub what: What,
    pub at: Option<Vec2>,
    /// It touched the player's side, or somebody of his was there to see it.
    pub seen: bool,
}

impl Deed {
    pub fn told(tick: u64, event: Event) -> Deed {
        Deed { tick, what: What::Told(event), at: None, seen: true }
    }
}

/// A building of any side, for the day it is no more.
#[derive(Clone, Copy, Debug)]
struct Piece {
    owner: u64,
    kind: BuildingKind,
    at: Vec2,
    struck: Option<u64>,
}

#[derive(Resource, Default)]
struct Pieces(HashMap<u64, Piece>);

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Past {
    /// One sample for each `EVERY` ticks, by player.
    pub samples: Vec<(u64, Vec<Sample>)>,
    pub deeds: Vec<Deed>,
    pub companies: HashMap<u64, Remembered>,
}

impl Past {
    /// Forget whatever has not happened yet, when the match is wound back.
    fn unwind(&mut self, to: u64) {
        self.deeds.retain(|d| d.tick <= to);
        for (_, s) in &mut self.samples {
            s.truncate((to / EVERY) as usize + 1);
        }
        for c in self.companies.values_mut() {
            c.gone = c.gone.filter(|&t| t <= to);
        }
    }

    pub fn length(&self) -> usize {
        self.samples.iter().map(|(_, s)| s.len()).max().unwrap_or(0)
    }

    /// Whoever leads on Cause changes hands for the last time here.
    pub fn turning_point(&self, a: u64, b: u64) -> Option<u64> {
        let of = |id: u64| self.samples.iter().find(|(p, _)| *p == id).map(|(_, s)| s);
        let (a, b) = (of(a)?, of(b)?);
        let lead: Vec<i32> = a.iter().zip(b).map(|(a, b)| (a.cause - b.cause).signum()).collect();
        let last = lead.iter().rev().find(|&&l| l != 0)?;
        let i = lead.iter().rposition(|l| l != last && *l != 0)?;
        Some((i as u64 + 1) * EVERY)
    }
}

/// A company sees what happens this near it.
const EYES: f32 = 28.;
/// Struck so lately, a piece that is gone was brought down and not taken down.
const FRESH: u64 = 90 * TICKS_PER_SECOND;
/// The same men on the same walls are one storm until this long has passed.
const STORM: u64 = 300 * TICKS_PER_SECOND;
/// Men on the walls who make a storm, and how near the Keep they are in the town.
const A_FEW: u32 = 3;
const TOWN: f32 = 9.;

#[derive(bevy::ecs::system::SystemParam)]
struct Witness<'w, 's> {
    me: Res<'w, Me>,
    army: Res<'w, ArmyFacts>,
    war: Res<'w, WarFacts>,
    sighted: Res<'w, Sighted>,
    companies: Query<'w, 's, (&'static GameId, &'static Owner, &'static Company)>,
    built: Query<'w, 's, (&'static GameId, &'static Owner, &'static Building, Option<&'static Struck>), Or<(Changed<Building>, Changed<Owner>, Changed<Struck>)>>,
}

impl Witness<'_, '_> {
    fn ours(&self, owner: u64) -> bool {
        owner == self.me.id || self.war.banner(owner).is_some_and(|b| b.team == self.me.team)
    }

    fn near(&self, at: Vec2) -> bool {
        self.me.above || self.army.companies.iter().any(|c| c.at.distance(at) < EYES)
    }

    /// Where a company is, if the player can know it.
    fn place(&self, company: u64) -> Option<Vec2> {
        let his = || self.sighted.0.companies.iter().find(|b| b.id == company).map(|b| v2(b.at));
        self.army.get(company).map(|c| c.at).or_else(his)
    }

    /// Whose company it is, where it stood, and whether the player saw it.
    fn company(&self, past: &Past, id: u64) -> (Option<Vec2>, bool) {
        let at = self.place(id);
        let kept = past.companies.get(&id);
        let ours = kept.is_some_and(|r| self.ours(r.owner));
        (at.or(kept.and_then(|r| r.at)), ours || at.is_some() || self.me.above)
    }
}

/// Follows every frame, for a message waits two frames for its reader and no
/// longer.
fn listen(tick: Res<Tick>, w: Witness, mut news: MessageReader<Happened>, mut past: ResMut<Past>, mut pieces: ResMut<Pieces>, mut last: Local<u64>) {
    if tick.0 < std::mem::replace(&mut *last, tick.0) {
        past.unwind(tick.0);
    }
    for (id, o, c) in &w.companies {
        if !past.companies.contains_key(&id.0) {
            let row = Remembered { owner: o.0, kind: c.kind, number: c.number, kills: c.kills, honours: c.honours, gone: None, at: w.place(id.0) };
            past.companies.insert(id.0, row);
        }
    }
    for (id, o, b, struck) in &w.built {
        if b.state != BuildState::Rubble {
            pieces.0.insert(id.0, Piece { owner: o.0, kind: b.kind, at: v2(b.centre()), struck: struck.map(|s| s.0) });
        }
    }
    for h in news.read() {
        let (what, (at, seen)) = match h.event {
            Event::Shot { .. } | Event::Fell { .. } | Event::Thrown { .. } | Event::Raised { .. } | Event::Signal { .. } | Event::Gift { .. } => continue,
            Event::Broke { company } | Event::Rallied { company } | Event::Shattered { company } => {
                (What::Told(h.event), w.company(&past, company))
            }
            Event::Razed { building, owner } => {
                let Some(p) = pieces.0.remove(&building) else { continue };
                let line = joins_walls(p.kind) || p.kind == BuildingKind::Keep || saladin_sim::structure_def(p.kind).pen == Pen::Line;
                if !line || p.struck.is_none_or(|t| t + FRESH < h.tick) {
                    continue;
                }
                (What::Breached { of: owner, kind: p.kind }, (Some(p.at), w.ours(owner) || w.near(p.at)))
            }
            event => (What::Told(event), (None, true)),
        };
        if let Event::Shattered { company } = h.event
            && let Some(c) = past.companies.get_mut(&company)
        {
            c.gone = Some(h.tick);
        }
        // A recording wound back tells again what came before.
        let known = |d: &Deed| d.tick == h.tick && d.what == what;
        if !past.deeds.iter().any(known) {
            past.deeds.push(Deed { tick: h.tick, what, at, seen });
        }
    }
}

type Foot = (&'static Owner, &'static Body);

/// The sim tells nobody that men are over a wall, so the interface looks.
fn watch_walls(tick: Res<Tick>, works: Res<Works>, w: Witness, men: Query<Foot, With<Soldier>>, pieces: Res<Pieces>, mut past: ResMut<Past>, mut last: Local<u64>) {
    let now = tick.0 / TICKS_PER_SECOND;
    if std::mem::replace(&mut *last, now) == now {
        return;
    }
    let team = |id: u64| w.war.banner(id).map(|b| b.team);
    let keeps: Vec<(u64, Option<u8>, Vec2)> =
        pieces.0.values().filter(|p| p.kind == BuildingKind::Keep).map(|p| (p.owner, team(p.owner), p.at)).collect();
    let mut up: HashMap<(u64, u64), (u32, V2)> = HashMap::default();
    let mut within: HashMap<(u64, u64), (u32, V2)> = HashMap::default();
    for (o, b) in &men {
        let side = team(o.0);
        if b.layer != saladin_sim::Layer::Ground
            && let Some(cell) = works.cell(Tile::under(b.pos)).filter(|c| c.owner != 0 && Some(c.team) != side)
        {
            let few = up.entry((o.0, cell.owner)).or_insert((0, b.pos));
            few.0 += 1;
        }
        let at = v2(b.pos);
        for (owner, ..) in keeps.iter().filter(|(_, t, keep)| *t != side && keep.distance(at) < TOWN) {
            within.entry((o.0, *owner)).or_insert((0, b.pos)).0 += 1;
        }
    }
    let mut add = |by: u64, of: u64, at: V2, what: What| {
        let told = past.deeds.iter().rev().take_while(|d| d.tick + STORM > tick.0).any(|d| d.what == what);
        if !told {
            let at = v2(at);
            past.deeds.push(Deed { tick: tick.0, what, at: Some(at), seen: w.ours(by) || w.ours(of) || w.near(at) });
        }
    };
    let mut told: Vec<_> = up.into_iter().map(|((by, of), (n, at))| (by, of, n, at, What::Climbed { by, of })).collect();
    told.extend(within.into_iter().map(|((by, of), (n, at))| (by, of, n, at, What::Entered { by, of })));
    told.sort_by_key(|t| (t.0, t.1));
    for (by, of, _, at, what) in told.into_iter().filter(|t| t.2 >= A_FEW) {
        add(by, of, at, what);
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Rows<'w, 's> {
    realms: Query<'w, 's, (&'static GameId, &'static Cause, &'static Treasury), With<Realm>>,
    companies: Query<'w, 's, (&'static GameId, &'static Owner, &'static Company)>,
    men: Query<'w, 's, (&'static Owner, &'static Soldier), With<Member>>,
    settlers: Query<'w, 's, &'static Owner, With<Settler>>,
}

fn record(tick: Res<Tick>, rows: Rows, w: Witness, mut past: ResMut<Past>, mut last: Local<Option<u64>>) {
    let beat = tick.0 / EVERY;
    if last.replace(beat) == Some(beat) {
        return;
    }
    let mut strength: HashMap<u64, Fx> = HashMap::default();
    for (o, s) in &rows.men {
        *strength.entry(o.0).or_default() += strength_of(s.kind, 1);
    }
    let mut people: HashMap<u64, i32> = HashMap::default();
    for o in &rows.settlers {
        *people.entry(o.0).or_default() += 1;
    }
    for (id, cause, stock) in &rows.realms {
        let sample = Sample {
            cause: cause.left.max(0) / 10,
            strength: strength.get(&id.0).map_or(0, |s| (*s * 100).to_num()),
            people: people.get(&id.0).copied().unwrap_or(0),
            food: stock.0.get(Good::Food),
            gold: stock.0.get(Good::Gold),
        };
        match past.samples.iter_mut().find(|(p, _)| *p == id.0) {
            Some((_, s)) => s.push(sample),
            None => past.samples.push((id.0, vec![sample])),
        }
    }
    past.samples.sort_by_key(|(p, _)| *p);
    // Merged, sent home or killed to the last man: the sim says so only by
    // having it no longer.
    let live: HashSet<u64> = rows.companies.iter().map(|(id, ..)| id.0).collect();
    for (id, c) in &mut past.companies {
        if c.gone.is_none() && !live.contains(id) {
            c.gone = Some(tick.0);
        }
    }
    for (id, o, c) in &rows.companies {
        let at = w.place(id.0).or_else(|| past.companies.get(&id.0)?.at);
        past.companies.insert(
            id.0,
            Remembered { owner: o.0, kind: c.kind, number: c.number, kills: c.kills, honours: c.honours, gone: None, at },
        );
    }
}

fn forget(mut past: ResMut<Past>, mut pieces: ResMut<Pieces>) {
    *past = Past::default();
    *pieces = Pieces::default();
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Past>()
        .init_resource::<Pieces>()
        .add_message::<Happened>()
        .add_systems(OnEnter(saladin_bridge::Screen::Loading), forget)
        .add_systems(
            Update,
            (listen, (watch_walls, record).chain().run_if(turn(Book::Past))).chain().in_set(Gather).after(super::town::TownSet),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_turning_point_is_the_last_time_the_lead_changed() {
        let line = |v: &[i32]| v.iter().map(|&cause| Sample { cause, ..default() }).collect::<Vec<_>>();
        let past = Past {
            samples: vec![(1, line(&[1000, 900, 700, 650, 640])), (2, line(&[1000, 950, 800, 600, 300]))],
            ..default()
        };
        assert_eq!(past.turning_point(1, 2), Some(3 * EVERY));
        assert_eq!(past.turning_point(1, 9), None);
        let even = Past { samples: vec![(1, line(&[9, 8])), (2, line(&[9, 7]))], ..default() };
        assert_eq!(even.turning_point(1, 2), None, "nobody overtook anybody");
    }
}
