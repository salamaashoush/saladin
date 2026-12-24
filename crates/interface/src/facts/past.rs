//! What the match looked like as it went, for the story told afterwards.

use super::army::ArmyFacts;
use super::{Book, Gather, turn};
use crate::state::Happened;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use saladin_protocol::{Cause, Company, Event, GameId, Member, Owner, Realm, Settler, Soldier, TICKS_PER_SECOND, Tick, Treasury};
use saladin_sim::companies::strength_of;
use saladin_sim::{CompanyKind, Fx, Good};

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
    /// Where it was last seen, for those of the player.
    pub at: Option<Vec2>,
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Past {
    /// One sample for each `EVERY` ticks, by player.
    pub samples: Vec<(u64, Vec<Sample>)>,
    pub events: Vec<(u64, Event)>,
    pub companies: HashMap<u64, Remembered>,
}

impl Past {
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

#[derive(bevy::ecs::system::SystemParam)]
struct Rows<'w, 's> {
    realms: Query<'w, 's, (&'static GameId, &'static Cause, &'static Treasury), With<Realm>>,
    companies: Query<'w, 's, (&'static GameId, &'static Owner, &'static Company)>,
    men: Query<'w, 's, (&'static Owner, &'static Soldier), With<Member>>,
    settlers: Query<'w, 's, &'static Owner, With<Settler>>,
}

fn record(tick: Res<Tick>, rows: Rows, army: Res<ArmyFacts>, mut news: MessageReader<Happened>, mut past: ResMut<Past>, mut last: Local<Option<u64>>) {
    let beat = tick.0 / EVERY;
    if last.is_some_and(|l| beat < l) {
        // Wound back, or another match.
        *past = Past::default();
        *last = None;
    }
    for h in news.read() {
        if matches!(h.event, Event::Shot { .. } | Event::Fell { .. } | Event::Thrown { .. }) {
            continue;
        }
        if let Event::Shattered { company } = h.event
            && let Some(c) = past.companies.get_mut(&company)
        {
            c.gone = Some(h.tick);
        }
        past.events.push((h.tick, h.event));
    }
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
    for (id, c) in &mut past.companies {
        if c.gone.is_none() && rows.companies.iter().all(|(live, ..)| live.0 != *id) {
            c.gone = Some(tick.0);
        }
    }
    for (id, o, c) in &rows.companies {
        let at = army.get(id.0).map(|c| c.at).or_else(|| past.companies.get(&id.0)?.at);
        past.companies.insert(
            id.0,
            Remembered { owner: o.0, kind: c.kind, number: c.number, kills: c.kills, honours: c.honours, gone: None, at },
        );
    }
}

fn forget(mut past: ResMut<Past>) {
    *past = Past::default();
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Past>()
        .add_message::<Happened>()
        .add_systems(OnEnter(saladin_bridge::Screen::Loading), forget)
        .add_systems(Update, record.in_set(Gather).run_if(turn(Book::Past)));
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
