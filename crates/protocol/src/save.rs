//! Save/load as a deterministic ECS snapshot (replaces the SpacetimeDB
//! mirror-table save system). The snapshot captures every sim row plus the
//! lockstep-critical resources (tick, id counter, rng, world seed); restoring
//! rebuilds the world bit-identically, so a loaded single-player match
//! continues exactly where it left off.

use crate::components::*;
use crate::{MatchStats, NextEntityId, PlayerStats, SimRng, Tick, WorldConfig};
use bevy_ecs::prelude::*;
use saladin_sim::Rng;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct SaveRow {
    id: u64,
    match_id: u64,
    owner: Option<u64>,
    pos: Option<Pos>,
    unit: Option<Unit>,
    building: Option<Building>,
    node: Option<ResourceNode>,
    field: Option<FieldOf>,
    crop: Option<Crop>,
    player: Option<Player>,
    bot: Option<Bot>,
    research: Option<Research>,
}

/// The payload is not self-describing, so any change to a saved component must
/// bump this. A save from another version is refused, never reinterpreted.
pub const SAVE_VERSION: u32 = 13;

const HEADER: [u8; 12] = {
    let v = SAVE_VERSION.to_le_bytes();
    [b'S', b'A', b'L', b'A', b'D', b'I', b'N', 0, v[0], v[1], v[2], v[3]]
};

#[derive(Serialize, Deserialize)]
pub struct SaveGame {
    pub seed: u64,
    pub tick: u64,
    pub next_id: u64,
    rng: Rng,
    matches: Vec<MatchInfo>,
    rows: Vec<SaveRow>,
    stats: Vec<(u64, PlayerStats)>,
    entries: Vec<(u64, EnterTarget)>,
    routes: Vec<(u64, PendingRoute)>,
    growth: Vec<(u64, GrowthCredit)>,
}

/// Capture the whole sim state. Render/UI state is derived, never saved.
pub fn snapshot(world: &mut World) -> SaveGame {
    let mut rows = Vec::new();
    {
        let mut q = world.query::<(
            &GameId,
            &MatchId,
            Option<&Owner>,
            Option<&Pos>,
            Option<&Unit>,
            Option<&Building>,
            Option<&ResourceNode>,
            Option<&FieldOf>,
            Option<&Crop>,
            Option<&Player>,
            Option<&Bot>,
            Option<&Research>,
        )>();
        for (g, m, owner, pos, unit, building, node, field, crop, player, bot, research) in
            q.iter(world)
        {
            rows.push(SaveRow {
                id: g.0,
                match_id: m.0,
                owner: owner.map(|o| o.0),
                pos: pos.copied(),
                unit: unit.cloned(),
                building: building.copied(),
                node: node.copied(),
                field: field.copied(),
                crop: crop.copied(),
                player: player.cloned(),
                bot: bot.copied(),
                research: research.copied(),
            });
        }
    }
    rows.sort_by_key(|r| r.id);
    let mut matches: Vec<MatchInfo> = {
        let mut q = world.query::<&MatchInfo>();
        q.iter(world).cloned().collect()
    };
    matches.sort_by_key(|m| m.match_id);
    let mut stats: Vec<_> = world.resource::<MatchStats>().0.iter().map(|(&id, &totals)| (id, totals)).collect();
    stats.sort_by_key(|(id, _)| *id);
    let mut entries: Vec<_> = world.query::<(&GameId, &EnterTarget)>().iter(world)
        .map(|(id, entry)| (id.0, *entry)).collect();
    entries.sort_by_key(|(id, _)| *id);
    let mut routes: Vec<_> = world.query::<(&GameId, &PendingRoute)>().iter(world)
        .map(|(id, route)| (id.0, *route)).collect();
    routes.sort_by_key(|(id, _)| *id);
    let mut growth: Vec<_> = world.query::<(&GameId, &GrowthCredit)>().iter(world)
        .map(|(id, credit)| (id.0, *credit)).collect();
    growth.sort_by_key(|(id, _)| *id);
    SaveGame {
        seed: world.resource::<WorldConfig>().seed,
        tick: world.resource::<Tick>().0,
        next_id: world.resource::<NextEntityId>().0,
        rng: world.resource::<SimRng>().0,
        matches,
        rows,
        stats,
        entries,
        routes,
        growth,
    }
}

/// Replace the sim state with a snapshot. The caller is responsible for being
/// between lockstep ticks (single-player load at match start).
pub fn restore(world: &mut World, save: SaveGame) {
    // tear down whatever sim rows exist
    let old: Vec<Entity> = {
        let mut q = world.query_filtered::<Entity, bevy_ecs::query::Or<(With<GameId>, With<MatchInfo>)>>();
        q.iter(world).collect()
    };
    for e in old {
        world.despawn(e);
    }

    world.resource_mut::<WorldConfig>().seed = save.seed;
    world.resource_mut::<Tick>().0 = save.tick;
    world.resource_mut::<NextEntityId>().0 = save.next_id;
    world.resource_mut::<SimRng>().0 = save.rng;
    world.resource_mut::<MatchStats>().0 = save.stats.into_iter().collect();

    for m in save.matches {
        world.spawn(m);
    }
    let entries: bevy_platform::collections::HashMap<_, _> = save.entries.into_iter().collect();
    let routes: bevy_platform::collections::HashMap<_, _> = save.routes.into_iter().collect();
    let growth: bevy_platform::collections::HashMap<_, _> = save.growth.into_iter().collect();
    for r in save.rows {
        let mut e = world.spawn((GameId(r.id), MatchId(r.match_id)));
        if let Some(entry) = entries.get(&r.id) { e.insert(*entry); }
        if let Some(route) = routes.get(&r.id) { e.insert(*route); }
        if let Some(credit) = growth.get(&r.id) { e.insert(*credit); }
        if let Some(o) = r.owner {
            e.insert(Owner(o));
        }
        if let Some(p) = r.pos {
            e.insert(p);
        }
        if let Some(u) = r.unit {
            e.insert(u);
        }
        if let Some(b) = r.building {
            e.insert(b);
        }
        if let Some(n) = r.node {
            e.insert(n);
        }
        if let Some(f) = r.field {
            e.insert(f);
        }
        if let Some(c) = r.crop {
            e.insert(c);
        }
        if let Some(p) = r.player {
            e.insert(p);
        }
        if let Some(b) = r.bot {
            e.insert(b);
        }
        if let Some(rr) = r.research {
            e.insert(rr);
        }
    }
}

pub fn to_bytes(save: &SaveGame) -> Vec<u8> {
    let mut bytes = HEADER.to_vec();
    bytes.extend(bitcode::serialize(save).expect("savegame serializes"));
    bytes
}

/// `None` for a foreign file, a damaged one, or a save from another build.
pub fn from_bytes(bytes: &[u8]) -> Option<SaveGame> {
    bitcode::deserialize(bytes.strip_prefix(&HEADER)?).ok()
}
