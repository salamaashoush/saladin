use super::{Book, Gather, Me, turn};
use crate::places::{self, Place};
use crate::theme::Side;
use bevy::prelude::*;
use saladin_protocol::{
    Building, Cause, Control, Council, GameId, Map, Match, Mind, Offer, Owner, Phase, Realm, Siege, Site, TICKS_PER_SECOND, Terms, Tick,
};
use saladin_sim::cause::CAUSE_CALLS;
use saladin_sim::mind::Plan;
use saladin_sim::planner::voice::{Names, bearing};
use saladin_sim::{Faction, Grant, Moment, SiteKind, Tile};
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    pub id: u64,
    pub name: String,
    pub faction: Faction,
    pub team: u8,
    pub seat: u8,
    pub home: Tile,
    pub side: Side,
    pub control: Control,
    pub stewarded: bool,
    pub fallen: bool,
    /// Whole points left, out of a thousand.
    pub cause: i32,
    /// Hundredths of a point lost a second, over the last ten seconds.
    pub drain: i32,
    /// Shut up in his castle by a host.
    pub beset: bool,
    /// Offers of help already behind them.
    pub calls: u8,
    pub sites: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiteFact {
    pub id: u64,
    pub kind: SiteKind,
    pub name: String,
    pub at: Tile,
    pub owner: u64,
    pub claimant: u64,
    /// Hundredths of the way to being taken.
    pub claim: i32,
    pub grant: Grant,
    /// Seconds of unrest left.
    pub unrest: i32,
    pub linked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiegeFact {
    pub place: u64,
    pub at: Vec2,
    pub name: String,
    /// Mine is the place, or mine is the camp around it.
    pub mine: bool,
    pub other: u64,
    pub terms: Terms,
    pub seconds: i32,
    /// Seconds until terms may be offered, and until an offer lapses.
    pub until_offer: i32,
    pub answer_in: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AllyMind {
    pub id: u64,
    pub plan: Option<Plan>,
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct WarFacts {
    pub banners: Vec<Banner>,
    pub sites: Vec<SiteFact>,
    pub sieges: Vec<SiegeFact>,
    pub minds: Vec<AllyMind>,
    pub offer: Option<(Offer, i32)>,
    pub council: Option<Moment>,
    pub council_made: Council,
    pub seconds: u64,
    pub paused: bool,
    pub over: bool,
}

impl WarFacts {
    pub fn banner(&self, id: u64) -> Option<&Banner> {
        self.banners.iter().find(|b| b.id == id)
    }

    pub fn site(&self, id: u64) -> Option<&SiteFact> {
        self.sites.iter().find(|s| s.id == id)
    }

    pub fn city(&self) -> Option<&SiteFact> {
        self.sites.iter().find(|s| s.kind == SiteKind::City)
    }

    pub fn name_of(&self, id: u64) -> &str {
        self.banner(id).map_or("Nobody", |b| b.name.as_str())
    }

    /// What the commander of `id` needs to speak of places as he sees them, from
    /// his own Keep.
    pub fn aloud<T>(&self, id: u64, say: impl FnOnce(&Names) -> T) -> T {
        let home = self.banner(id).map_or(Tile::new(0, 0), |b| b.home);
        say(&Names { player: &|p| self.name_of(p).to_owned(), side: &|t| bearing(home, t) })
    }

    pub fn nearest(&self, at: Vec2) -> Option<&SiteFact> {
        let far = |s: &&SiteFact| Vec2::new(s.at.tx as f32, s.at.ty as f32).distance_squared(at) as i32;
        self.sites.iter().min_by_key(far)
    }
}

/// Names of this map's places, laid once with the map.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Places(pub Vec<Place>);

fn name_places(map: Option<Res<Map>>, mut places: ResMut<Places>) {
    if let Some(map) = map.filter(|m| m.is_changed()) {
        places.0 = places::name(&map);
    }
}

/// Every side's Cause over the last ten seconds.
#[derive(Default)]
struct Falling(VecDeque<(u64, Vec<(u64, i32)>)>);

type SiegeRow = (&'static GameId, &'static Owner, &'static Siege, Option<&'static Building>, Option<&'static Site>);

#[derive(bevy::ecs::system::SystemParam)]
struct Rows<'w, 's> {
    realms: Query<'w, 's, (&'static GameId, &'static Realm, &'static Cause, &'static Council, Option<&'static Mind>)>,
    sites: Query<'w, 's, (&'static GameId, &'static Owner, &'static Site)>,
    sieges: Query<'w, 's, SiegeRow>,
}

fn gather(
    me: Res<Me>,
    tick: Res<Tick>,
    game: Res<Match>,
    map: Option<Res<Map>>,
    places: Res<Places>,
    rows: Rows,
    mut falling: Local<Falling>,
    mut facts: ResMut<WarFacts>,
) {
    let secs = |until: u64| until.saturating_sub(tick.0).div_ceil(TICKS_PER_SECOND) as i32;
    if falling.0.back().is_none_or(|(t, _)| *t > tick.0 || tick.0 - *t >= TICKS_PER_SECOND) {
        if falling.0.back().is_some_and(|(t, _)| *t > tick.0) {
            falling.0.clear();
        }
        falling.0.push_back((tick.0, rows.realms.iter().map(|r| (r.0.0, r.2.left)).collect()));
        while falling.0.len() > 11 {
            falling.0.pop_front();
        }
    }
    let held = |id: u64| rows.sites.iter().filter(|s| s.1.0 == id).count() as i32;
    let mut banners: Vec<Banner> = rows
        .realms
        .iter()
        .map(|(id, r, c, ..)| {
            let drain = falling.0.front().filter(|(t, _)| *t < tick.0).and_then(|(t, was)| {
                let then = was.iter().find(|(i, _)| *i == id.0)?.1;
                Some(((then - c.left).max(0) * 10 * TICKS_PER_SECOND as i32) / (tick.0 - t) as i32)
            });
            Banner {
                id: id.0,
                name: r.name.clone(),
                faction: r.faction,
                team: r.team,
                seat: r.colour,
                home: map.as_ref().and_then(|m| m.seats().get(usize::from(r.colour))).map_or(Tile::new(0, 0), |s| s.keep),
                side: me.side(id.0, r.team),
                control: r.control,
                stewarded: r.stewarded,
                fallen: r.fallen_at.is_some(),
                cause: c.left.max(0) / 10,
                drain: drain.unwrap_or(0),
                beset: r.fallen_at.is_none() && c.beset(tick.0),
                calls: CAUSE_CALLS.iter().filter(|&&at| c.left < at).count() as u8,
                sites: held(id.0),
            }
        })
        .collect();
    banners.sort_by_key(|b| (b.side as u8, b.team, b.seat));
    let mut sites: Vec<SiteFact> = rows
        .sites
        .iter()
        .map(|(id, o, s)| SiteFact {
            id: id.0,
            kind: s.kind,
            name: places.0.iter().find(|p| p.at == s.at).map_or_else(|| "A nameless place".into(), |p| p.name.clone()),
            at: s.at,
            owner: o.0,
            claimant: s.claimant,
            claim: (s.claim * 100).round().to_num::<i32>().clamp(0, 100),
            grant: s.grant,
            unrest: secs(s.settled_at),
            linked: s.linked,
        })
        .collect();
    sites.sort_by_key(|s| s.id);
    let owner_name = |id: u64| banners.iter().find(|b| b.id == id).map_or("nobody", |b| b.name.as_str());
    let mut sieges: Vec<SiegeFact> = rows
        .sieges
        .iter()
        .filter(|(_, o, s, ..)| o.0 == me.id || s.by == me.id)
        .map(|(id, o, s, b, site)| {
            let at = b.map(|b| b.centre()).or_else(|| site.map(|s| s.at.centre())).unwrap_or(saladin_sim::V2::ZERO);
            let rest = match s.terms {
                Terms::Refused { until } => secs(until),
                _ => 0,
            };
            SiegeFact {
                place: id.0,
                at: super::v2(at),
                name: site
                    .and_then(|s| places.0.iter().find(|p| p.at == s.at))
                    .map(|p| p.name.clone())
                    .or_else(|| b.map(|b| if o.0 == me.id { format!("Your {}", b.def().label) } else { format!("The {} of {}", b.def().label, owner_name(o.0)) }))
                    .unwrap_or_else(|| "The place".into()),
                mine: o.0 == me.id,
                other: if o.0 == me.id { s.by } else { o.0 },
                terms: s.terms,
                seconds: ((tick.0 - s.since.min(tick.0)) / TICKS_PER_SECOND) as i32,
                until_offer: secs(s.since + 60 * TICKS_PER_SECOND).max(rest),
                answer_in: match s.terms {
                    Terms::Offered { until } => secs(until),
                    _ => 0,
                },
            }
        })
        .collect();
    sieges.sort_by_key(|s| s.place);
    let mut minds: Vec<AllyMind> = rows
        .realms
        .iter()
        .filter(|(id, r, ..)| id.0 != me.id && r.team == me.team)
        .filter_map(|(id, _, _, _, m)| {
            m.map(|m| AllyMind { id: id.0, plan: m.plan.clone() })
        })
        .collect();
    minds.sort_by_key(|m| m.id);
    let own = rows.realms.iter().find(|r| r.0.0 == me.id);
    facts.set_if_neq(WarFacts {
        banners,
        sites,
        sieges,
        minds,
        offer: own.and_then(|r| r.2.offer).map(|o| (o, secs(o.until))),
        council: own.and_then(|r| r.3.open),
        council_made: own.map(|r| r.3.clone()).unwrap_or_default(),
        seconds: tick.0 / TICKS_PER_SECOND,
        paused: game.phase == Phase::Paused,
        over: game.phase == Phase::Over,
    });
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<WarFacts>().init_resource::<Places>().add_systems(
        Update,
        (name_places, gather.run_if(turn(Book::War).or_else(resource_changed::<Match>))).chain().in_set(Gather).after(super::town::TownSet),
    );
}
