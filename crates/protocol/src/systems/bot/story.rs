//! Reads a bot's mind aloud: its present plan for its allies, its journal for
//! everybody once the match is over.

use super::hand::skill_of;
use crate::*;
use saladin_sim::mind::Turn;
use saladin_sim::planner::voice::{self, Names, bearing};
use saladin_sim::{Persona, Tile};

/// One line of the story of a match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub tick: u64,
    pub turn: Turn,
    pub says: String,
}

fn with_names<T>(world: &World, player: u64, f: impl FnOnce(&Names) -> T) -> T {
    let name = |p: u64| get::<Realm>(world, p).map_or("nobody".into(), |r| r.name.clone());
    let realm = get::<Realm>(world, player);
    let home = realm
        .and_then(|r| world.get_resource::<Map>()?.seats().get(usize::from(r.colour)).map(|s| s.keep))
        .unwrap_or(Tile::new(0, 0));
    let side = |t: Tile| bearing(home, t);
    f(&Names { player: &name, side: &side })
}

/// What an ally hears when he asks this bot what it is doing. Nobody else may
/// be told while the match runs.
pub fn says(world: &World, player: u64) -> Option<String> {
    let plan = get::<Mind>(world, player)?.plan.clone()?;
    Some(with_names(world, player, |n| voice::plan(&plan, n)))
}

/// The match as this bot lived it, from its own reasons.
pub fn story(world: &World, player: u64) -> Vec<Line> {
    let Some(mind) = get::<Mind>(world, player) else { return Vec::new() };
    with_names(world, player, |n| {
        mind.journal.iter().map(|t| Line { tick: t.tick, turn: t.turn, says: voice::thought(t, n) }).collect()
    })
}

/// A shout for everybody to hear at the last turn of its fortunes.
pub fn bark(world: &World, player: u64) -> Option<(&'static str, &'static str)> {
    let mind = get::<Mind>(world, player)?;
    let last = mind.journal.last()?;
    let r = get::<Realm>(world, player)?;
    let persona = match r.control {
        Control::Bot { persona, .. } => persona,
        Control::Human => Persona::Steward,
    };
    let who = voice::speaker(r.faction, persona).name;
    debug_assert!(skill_of(world, player).look > 0);
    Some((who, voice::bark(r.faction, persona, last.turn, last.tick as u32)))
}
