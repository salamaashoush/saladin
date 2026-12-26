//! The opponent. It looks through its team's eyes, thinks in layers that each
//! take their turn, and answers with the same commands a player gives.
//!
//! What it believes, wants and remembers lives in `Mind` and is saved. The lie
//! of the land in `Study` follows from the map and is worked out again.

mod architect;
mod captain;
mod envoy;
mod eyes;
mod ferry;
mod fleet;
mod hand;
mod marshal;
mod steward;
mod strategist;
mod story;
mod siting;
mod study;

pub use siting::Siting;
pub use story::{Line, bark, says, story};

use crate::*;
use bevy_ecs::prelude::{Entity, IntoScheduleConfigs, Schedule, World};
use hand::Hand;
use saladin_sim::V2;
use saladin_sim::mind::{JOURNAL, Plan, Reason, Thought, Turn};
use std::sync::Arc;
use study::Study;

/// Ticks between the turns of two players, so that no tick carries everybody.
const STAGGER: u64 = 13;
/// Ticks between two looks at the walls.
const MASON: u64 = 160;
const MARSHAL: u64 = 20;
/// Least ticks between two councils of war, however great the surprise.
const BREATH: u64 = 60;

pub(super) fn add(schedule: &mut Schedule) {
    schedule.add_systems(think.in_set(SimSet::Think).run_if(super::running));
    schedule.add_systems(eyes::gather.in_set(SimSet::Close).after(super::outcome::judge).before(super::clock::hash));
}

fn think(world: &mut World) {
    let mut minded: Vec<(u64, Entity)> = Vec::new();
    for (id, e, r) in world.query::<(&GameId, Entity, &Realm)>().iter(world) {
        if r.minded() {
            minded.push((id.0, e));
        }
    }
    if minded.is_empty() {
        return;
    }
    minded.sort_unstable_by_key(|m| m.0);
    let map = world.resource::<Map>().clone();
    let mut study = world.remove_resource::<Study>().unwrap_or_default();
    study.keep_up(&map);
    let heard = std::mem::take(&mut world.resource_mut::<News>().0);
    for (n, &(player, e)) in minded.iter().enumerate() {
        let Some(mut mind) = world.get_mut::<Mind>(e).map(|mut m| std::mem::take(&mut *m)) else { continue };
        let now = world.resource::<Tick>().0 + n as u64 * STAGGER;
        let mut desk = Desk { map: &map, study: &mut study, orders: Vec::new(), sails: false };
        turn(world, &mut desk, player, &mut mind, now, &heard);
        let orders = desk.orders;
        if let Some(mut m) = world.get_mut::<Mind>(e) {
            *m = mind;
        }
        let mut out = world.resource_mut::<BotOrders>();
        out.0.extend(orders.into_iter().map(|c| (player, c)));
    }
    world.insert_resource(study);
}

/// What a bot has before it when it decides: the map, and where orders go.
struct Desk<'a> {
    map: &'a Map,
    study: &'a mut Study,
    orders: Vec<PlayerCommand>,
    /// Whether he whose turn it is has ships to cross water with.
    sails: bool,
}

impl Desk<'_> {
    /// How far everything is from a place for his host.
    fn field(&mut self, at: V2) -> Arc<Vec<u16>> {
        self.study.field(at, self.sails)
    }
}

/// One player's part of a tick. `now` is the tick on his own clock, which only
/// decides whose turn it is.
fn turn(world: &mut World, desk: &mut Desk, player: u64, mind: &mut Mind, now: u64, heard: &[Event]) {
    let skill = hand::skill_of(world, player);
    let due = |every: u64, at: u64| now % every == at;
    let look = due(skill.look, 0);
    let (whole, given) = get::<Realm>(world, player).expect("a minded realm").duties();
    let act = given.battle && due(skill.act, 4);
    let march = whole && due(MARSHAL, 6);
    let watch = !whole && given.watch && due(MARSHAL, 6);
    let general = whole && due(skill.think, 11);
    let town = (given.town || given.muster) && due(skill.town * TICKS_PER_SECOND, 17);
    let walls = given.town && due(MASON, 29);
    if !(look || act || march || watch || general || town || walls) && heard.is_empty() {
        return;
    }
    let h = Hand::read(world, player);
    if h.keep.is_none() && h.bands.is_empty() && h.buildings.is_empty() {
        return;
    }
    // Nobody plans a crossing while the sea is another's, unless to fetch his men home.
    let abroad = h.bands.iter().any(|b| b.host != 0 || h.overseas(b.at, h.seat));
    desk.sails = !h.hulls.is_empty() && (abroad || fleet::open_sea(&h, mind));
    if mind.wits.rivals.is_empty() {
        eyes::wake(world, desk.map, &h, mind);
    }
    eyes::hear(world, &h, mind, heard);
    if look {
        eyes::look(world, &h, mind);
    }
    let surprised = mind.wits.surprised && h.tick >= mind.wits.thought + BREATH;
    if general || (whole && surprised && look) {
        mind.wits.surprised = false;
        mind.wits.thought = h.tick;
        strategist::think(world, desk, &h, mind);
    }
    if march {
        marshal::march(world, desk, &h, mind);
        ferry::sail(desk, &h, mind);
        fleet::cruise(world, desk, &h, mind);
        envoy::speak(world, desk, &h, mind);
    }
    if watch {
        marshal::watch(desk, &h, mind);
    }
    if act {
        captain::lead(world, desk, &h, mind);
    }
    if town {
        steward::keep_house(world, desk, &h, mind, whole, given);
    }
    if walls {
        architect::raise_walls(world, desk, &h, mind);
    }
}

/// Write a turn of events into the journal, dropping the oldest.
fn note(mind: &mut Mind, tick: u64, plan: &Plan, turn: Turn, reason: Reason) {
    if mind.journal.len() >= JOURNAL {
        mind.journal.remove(0);
    }
    mind.journal.push(Thought {
        tick,
        goal: plan.goal,
        method: plan.method,
        reason,
        turn,
        spot: plan.spot,
        place: plan.place,
        against: plan.against,
        hope: plan.hope,
    });
}
