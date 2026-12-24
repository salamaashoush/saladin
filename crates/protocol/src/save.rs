//! Save/load as a deterministic ECS snapshot (replaces the SpacetimeDB
//! mirror-table save system). The snapshot captures every sim row plus the
//! lockstep-critical resources (tick, id counter, rng, world seed); restoring
//! rebuilds the world bit-identically, so a loaded single-player match
//! continues exactly where it left off.

use crate::components::*;
use crate::{MatchStats, NextEntityId, PlayerStats, SimRng, Tick, WorldConfig};
use bevy_ecs::prelude::*;
use saladin_sim::{Faction, Fx, GatherState, ResourceType, Rng, Stance, Stockpile, UnitKind, V2, ZERO};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct SaveRow<P = Player, U = Unit, B = Building> {
    id: u64,
    match_id: u64,
    owner: Option<u64>,
    pos: Option<Pos>,
    unit: Option<U>,
    building: Option<B>,
    node: Option<ResourceNode>,
    #[serde(default)]
    field: Option<FieldOf>,
    #[serde(default)]
    crop: Option<Crop>,
    player: Option<P>,
    bot: Option<Bot>,
    research: Option<Research>,
}

/// bincode is NOT self-describing: a component that gains a field decodes
/// old bytes as garbage (or EOF) rather than defaulting, and `#[serde(default)]`
/// cannot save it. The magic+version header turns that into a clean refusal.
pub const SAVE_MAGIC: u64 = 0x5361_6C61_4469_6E00;
pub const SAVE_VERSION: u32 = 12;

#[derive(Serialize, Deserialize)]
pub struct SaveGame<P = Player, U = Unit, B = Building> {
    magic: u64,
    version: u32,
    pub seed: u64,
    pub tick: u64,
    pub next_id: u64,
    rng: Rng,
    matches: Vec<MatchInfo>,
    rows: Vec<SaveRow<P, U, B>>,
    stats: Vec<(u64, PlayerStats)>,
    entries: Vec<(u64, EnterTarget)>,
    routes: Vec<(u64, PendingRoute)>,
    growth: Vec<(u64, GrowthCredit)>,
}

#[derive(Serialize, Deserialize)]
struct LegacySaveWide {
    magic: u64,
    version: u32,
    pub seed: u64,
    pub tick: u64,
    pub next_id: u64,
    rng: Rng,
    matches: Vec<MatchInfo>,
    rows: Vec<SaveRow>,
    stats: Vec<(u64, PlayerStats)>,
    entries: Vec<(u64, EnterTarget)>,
    routes: Vec<(u64, PendingRoute)>,
}

#[derive(Serialize, Deserialize)]
struct LegacyMatchInfo {
    match_id: u64,
    name: String,
    host: u64,
    status: saladin_sim::MatchStatus,
    seed: u32,
}

impl From<LegacyMatchInfo> for MatchInfo {
    fn from(info: LegacyMatchInfo) -> Self {
        Self { match_id: info.match_id, name: info.name, host: info.host,
            status: info.status, seed: u64::from(info.seed) }
    }
}

#[cfg(test)]
impl From<MatchInfo> for LegacyMatchInfo {
    fn from(info: MatchInfo) -> Self {
        Self { match_id: info.match_id, name: info.name, host: info.host,
            status: info.status, seed: info.seed.try_into().expect("legacy seed fits u32") }
    }
}

#[derive(Serialize, Deserialize)]
struct LegacySaveWithRoutes {
    magic: u64,
    version: u32,
    pub seed: u32,
    pub tick: u64,
    pub next_id: u64,
    rng: Rng,
    matches: Vec<LegacyMatchInfo>,
    rows: Vec<SaveRow>,
    stats: Vec<(u64, PlayerStats)>,
    entries: Vec<(u64, EnterTarget)>,
    routes: Vec<(u64, PendingRoute)>,
}

#[derive(Serialize, Deserialize)]
struct LegacySaveWithEntries {
    magic: u64,
    version: u32,
    pub seed: u32,
    pub tick: u64,
    pub next_id: u64,
    rng: Rng,
    matches: Vec<LegacyMatchInfo>,
    rows: Vec<SaveRow>,
    stats: Vec<(u64, PlayerStats)>,
    entries: Vec<(u64, EnterTarget)>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct LegacySaveWithStats<P, U, B> {
    magic: u64,
    version: u32,
    seed: u32,
    tick: u64,
    next_id: u64,
    rng: Rng,
    matches: Vec<LegacyMatchInfo>,
    rows: Vec<SaveRow<P, U, B>>,
    stats: Vec<(u64, PlayerStats)>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct LegacySaveGame<P, U> {
    magic: u64,
    version: u32,
    seed: u32,
    tick: u64,
    next_id: u64,
    rng: Rng,
    matches: Vec<LegacyMatchInfo>,
    rows: Vec<SaveRow<P, U, LegacyBuilding>>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct LegacyBuilding {
    kind: saladin_sim::BuildingKind,
    hp: i32,
    cooldown: Fx,
    rally: V2,
    state: BuildState,
    work: Fx,
    builders: i32,
    target_kind: saladin_sim::BuildingKind,
    queue: [u8; QUEUE_CAP],
    queue_len: u8,
    train_work: Fx,
}

impl From<LegacyBuilding> for Building {
    fn from(b: LegacyBuilding) -> Self {
        Self {
            kind: b.kind, hp: b.hp, cooldown: b.cooldown, rally: b.rally,
            state: b.state, work: b.work, builders: b.builders, target_kind: b.target_kind,
            queue: b.queue, queue_len: b.queue_len, train_work: b.train_work,
            repair_credit: [ZERO; 4],
        }
    }
}

impl<P: Into<Player>, U: Into<Unit>, B: Into<Building>> SaveRow<P, U, B> {
    fn migrate(self) -> SaveRow {
        SaveRow {
            id: self.id, match_id: self.match_id, owner: self.owner, pos: self.pos,
            unit: self.unit.map(Into::into), building: self.building.map(Into::into),
            node: self.node, field: self.field, crop: self.crop, player: self.player.map(Into::into),
            bot: self.bot, research: self.research,
        }
    }
}

impl<B: Into<Building>> LegacySaveWithStats<Player, Unit, B> {
    fn migrate(self) -> Option<SaveGame> {
        if !matches!(self.version, 7 | 8) { return None; }
        Some(SaveGame {
            magic: self.magic, version: SAVE_VERSION, seed: u64::from(self.seed), tick: self.tick,
            next_id: self.next_id, rng: self.rng, matches: self.matches.into_iter().map(Into::into).collect(),
            rows: self.rows.into_iter().map(SaveRow::migrate).collect(), stats: self.stats,
            entries: Vec::new(),
            routes: Vec::new(), growth: Vec::new(),
        })
    }
}

#[derive(Deserialize)]
struct LegacyPlayer {
    player_id: u64,
    name: String,
    faction: Faction,
    stock: Stockpile,
    color: u8,
    online: bool,
    keep: u64,
    defeated: bool,
    slot: u8,
    tech_mask: u64,
    hunger: i32,
}

impl From<LegacyPlayer> for Player {
    fn from(p: LegacyPlayer) -> Self {
        Self {
            player_id: p.player_id,
            name: p.name,
            faction: p.faction,
            stock: p.stock,
            color: p.color,
            online: p.online,
            keep: p.keep,
            defeated: p.defeated,
            slot: p.slot,
            tech_mask: p.tech_mask,
            hunger: p.hunger,
            food_credit: ZERO,
        }
    }
}

#[derive(Deserialize)]
struct LegacyUnit {
    kind: UnitKind,
    target: V2,
    has_target: bool,
    speed: Fx,
    gather_state: GatherState,
    target_node: u64,
    carrying: i32,
    carry_type: ResourceType,
    harvest_timer: Fx,
    hp: i32,
    attack_target: u64,
    attack_cd: i32,
    stance: Stance,
    morale: Fx,
    routing: bool,
    home: V2,
    garrisoned_in: u64,
    job_site: u64,
    path: Vec<V2>,
    path_idx: usize,
    heading: u8,
    order: u8,
    order_target: V2,
    anchor: V2,
    engage_slot: u8,
    charge_cd: i32,
    rally_cd: i32,
    setup_timer: Fx,
    ration: Fx,
}

impl From<LegacyUnit> for Unit {
    fn from(u: LegacyUnit) -> Self {
        Self {
            kind: u.kind,
            target: u.target,
            has_target: u.has_target,
            speed: u.speed,
            gather_state: u.gather_state,
            target_node: u.target_node,
            carrying: u.carrying,
            carry_type: u.carry_type,
            harvest_timer: u.harvest_timer,
            hp: u.hp,
            attack_target: u.attack_target,
            attack_cd: u.attack_cd,
            stance: u.stance,
            morale: u.morale,
            routing: u.routing,
            home: u.home,
            garrisoned_in: u.garrisoned_in,
            job_site: u.job_site,
            path: u.path,
            path_idx: u.path_idx,
            heading: u.heading,
            order: u.order,
            order_target: u.order_target,
            anchor: u.anchor,
            engage_slot: u.engage_slot,
            charge_cd: u.charge_cd,
            rally_cd: u.rally_cd,
            setup_timer: u.setup_timer,
            ration: u.ration,
            foraged_food: ZERO,
        }
    }
}

impl<P: Into<Player>, U: Into<Unit>> LegacySaveGame<P, U> {
    fn migrate(self) -> SaveGame {
        SaveGame {
            magic: self.magic,
            version: SAVE_VERSION,
            seed: u64::from(self.seed),
            tick: self.tick,
            next_id: self.next_id,
            rng: self.rng,
            matches: self.matches.into_iter().map(Into::into).collect(),
            rows: self.rows.into_iter().map(SaveRow::migrate).collect(),
            stats: Vec::new(),
            entries: Vec::new(),
            routes: Vec::new(), growth: Vec::new(),
        }
    }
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
        magic: SAVE_MAGIC,
        version: SAVE_VERSION,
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
    bincode::serde::encode_to_vec(save, bincode::config::legacy()).expect("savegame serializes")
}

pub fn from_bytes(bytes: &[u8]) -> Option<SaveGame> {
    if bytes.len() < 12 || u64::from_le_bytes(bytes[0..8].try_into().ok()?) != SAVE_MAGIC {
        return None;
    }
    match u32::from_le_bytes(bytes[8..12].try_into().ok()?) {
        SAVE_VERSION => {
            let (save, _): (SaveGame, _) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).ok()?;
            (save.seed >> 32 <= 4 && save.matches.iter().all(|m| m.seed >> 32 <= 4)).then_some(save)
        }
        11 => {
            let (save, _): (LegacySaveWide, _) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).ok()?;
            if save.seed >> 32 > 4 || save.matches.iter().any(|m| m.seed >> 32 > 4) { return None; }
            Some(SaveGame {
                magic: save.magic, version: SAVE_VERSION, seed: save.seed, tick: save.tick,
                next_id: save.next_id, rng: save.rng, matches: save.matches, rows: save.rows,
                stats: save.stats, entries: save.entries, routes: save.routes, growth: Vec::new(),
            })
        }
        10 => {
            let (save, _): (LegacySaveWithRoutes, _) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).ok()?;
            Some(SaveGame {
                magic: save.magic, version: SAVE_VERSION, seed: u64::from(save.seed), tick: save.tick,
                next_id: save.next_id, rng: save.rng,
                matches: save.matches.into_iter().map(Into::into).collect(), rows: save.rows,
                stats: save.stats, entries: save.entries, routes: save.routes, growth: Vec::new(),
            })
        }
        9 => {
            let (save, _): (LegacySaveWithEntries, _) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).ok()?;
            Some(SaveGame {
                magic: save.magic, version: SAVE_VERSION, seed: u64::from(save.seed), tick: save.tick,
                next_id: save.next_id, rng: save.rng, matches: save.matches.into_iter().map(Into::into).collect(), rows: save.rows,
                stats: save.stats, entries: save.entries, routes: Vec::new(), growth: Vec::new(),
            })
        }
        8 => {
            let (save, _): (LegacySaveWithStats<Player, Unit, Building>, _) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).ok()?;
            save.migrate()
        }
        7 => {
            let (save, _): (LegacySaveWithStats<Player, Unit, LegacyBuilding>, _) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).ok()?;
            save.migrate()
        }
        6 => {
            let (save, _): (LegacySaveGame<Player, Unit>, _) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).ok()?;
            Some(save.migrate())
        }
        4 | 5 => {
            let (save, _): (LegacySaveGame<LegacyPlayer, LegacyUnit>, _) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).ok()?;
            if save.version == 4 && save.seed & (1 << 31) != 0 {
                return None;
            }
            Some(save.migrate())
        }
        _ => None,
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    fn legacy_row(row: SaveRow) -> SaveRow<Player, Unit, LegacyBuilding> {
        SaveRow {
            id: row.id, match_id: row.match_id, owner: row.owner, pos: row.pos,
            unit: row.unit, node: row.node, field: row.field, crop: row.crop,
            player: row.player, bot: row.bot, research: row.research,
            building: row.building.map(|b| LegacyBuilding {
                kind: b.kind, hp: b.hp, cooldown: b.cooldown, rally: b.rally,
                state: b.state, work: b.work, builders: b.builders, target_kind: b.target_kind,
                queue: b.queue, queue_len: b.queue_len, train_work: b.train_work,
            }),
        }
    }

    #[test]
    fn version_eleven_keeps_world_and_orders_without_inventing_growth() {
        let mut app = bevy_app::App::new();
        app.add_plugins(crate::SimPlugin);
        app.world_mut().resource_mut::<WorldConfig>().seed = saladin_sim::compose_seed(4, 0);
        let current = snapshot(app.world_mut());
        let previous = LegacySaveWide {
            magic: current.magic, version: 11, seed: current.seed, tick: current.tick,
            next_id: current.next_id, rng: current.rng, matches: current.matches,
            rows: current.rows, stats: current.stats, entries: current.entries, routes: current.routes,
        };
        let bytes = bincode::serde::encode_to_vec(previous, bincode::config::legacy()).unwrap();
        let migrated = from_bytes(&bytes).unwrap();
        assert_eq!(migrated.seed, saladin_sim::compose_seed(4, 0));
        assert!(migrated.growth.is_empty());
    }

    #[test]
    fn version_ten_preserves_full_width_legacy_seeds_and_pending_orders() {
        let mut app = bevy_app::App::new();
        app.add_plugins(crate::SimPlugin);
        app.world_mut().resource_mut::<WorldConfig>().seed = u32::MAX as u64;
        let route = PendingRoute { goal: V2::new(Fx::from_num(10), Fx::from_num(20)), retry_at: 40, attempt: 2 };
        let entry = EnterTarget { host: 30, retry_at: 50, attempt: 3 };
        let current = snapshot(app.world_mut());
        let previous = LegacySaveWithRoutes {
            magic: current.magic, version: 10, seed: u32::MAX, tick: current.tick,
            next_id: current.next_id, rng: current.rng,
            matches: vec![LegacyMatchInfo { match_id: 1, name: "Salama".into(), host: 1,
                status: saladin_sim::MatchStatus::Active, seed: u32::MAX }],
            rows: current.rows, stats: current.stats, entries: vec![(20, entry)], routes: vec![(10, route)],
        };
        let bytes = bincode::serde::encode_to_vec(previous, bincode::config::legacy()).unwrap();
        let migrated = from_bytes(&bytes).unwrap();
        assert_eq!(migrated.seed, u32::MAX as u64);
        assert_eq!(migrated.matches[0].seed, u32::MAX as u64);
        assert_eq!(saladin_sim::seed_generation(migrated.seed), 1);
        assert_eq!(migrated.entries, vec![(20, entry)]);
        assert_eq!(migrated.routes, vec![(10, route)]);
    }

    #[test]
    fn version_nine_retains_entry_orders_without_inventing_routes() {
        let mut app = bevy_app::App::new();
        app.add_plugins(crate::SimPlugin);
        let mut current = snapshot(app.world_mut());
        let entry = EnterTarget { host: 10, retry_at: 120, attempt: 3 };
        current.entries.push((20, entry));
        let previous = LegacySaveWithEntries {
            magic: current.magic, version: 9, seed: current.seed.try_into().expect("legacy seed"), tick: current.tick,
            next_id: current.next_id, rng: current.rng, matches: current.matches.into_iter().map(Into::into).collect(),
            rows: current.rows, stats: current.stats, entries: current.entries,
        };
        let bytes = bincode::serde::encode_to_vec(previous, bincode::config::legacy()).unwrap();
        let migrated = from_bytes(&bytes).expect("genuine v9 layout must remain readable");
        assert_eq!(migrated.entries, vec![(20, entry)]);
        assert!(migrated.routes.is_empty());
    }

    #[test]
    fn version_six_rows_preserve_food_credits_when_results_are_added() {
        let mut app = bevy_app::App::new();
        app.add_plugins(crate::SimPlugin);
        app.world_mut().resource_mut::<crate::CommandQueue>().0.push(crate::PlayerCommand::Join {
            player_id: 1, name: "Salama".into(), faction: Faction::Ayyubid, match_id: 1,
        });
        crate::step(app.world_mut());
        for mut player in app.world_mut().query::<&mut Player>().iter_mut(app.world_mut()) {
            player.food_credit = saladin_sim::fx!("0.625");
        }
        let current = snapshot(app.world_mut());
        let previous = LegacySaveGame {
            magic: current.magic, version: 6, seed: current.seed.try_into().expect("legacy seed"), tick: current.tick,
            next_id: current.next_id, rng: current.rng, matches: current.matches.into_iter().map(Into::into).collect(),
            rows: current.rows.into_iter().map(legacy_row).collect(),
        };
        let bytes = bincode::serde::encode_to_vec(previous, bincode::config::legacy()).unwrap();
        let migrated = from_bytes(&bytes).expect("genuine v6 layout must remain readable");
        assert_eq!(migrated.version, SAVE_VERSION);
        assert!(migrated.stats.is_empty());
        assert_eq!(migrated.rows.iter().find_map(|row| row.player.as_ref()).unwrap().food_credit,
            saladin_sim::fx!("0.625"));
        restore(app.world_mut(), migrated);
        assert_eq!(app.world_mut().query::<&Player>().single(app.world()).unwrap().name, "Salama");
    }

    #[test]
    fn version_seven_preserves_results_and_initializes_repair_credit() {
        let mut app = bevy_app::App::new();
        app.add_plugins(crate::SimPlugin);
        app.world_mut().resource_mut::<crate::CommandQueue>().0.push(crate::PlayerCommand::Join {
            player_id: 1, name: "Salama".into(), faction: Faction::Ayyubid, match_id: 1,
        });
        crate::step(app.world_mut());
        app.world_mut().resource_mut::<MatchStats>().0.entry(1).or_default().trained = 37;
        let current = snapshot(app.world_mut());
        let previous = LegacySaveWithStats {
            magic: current.magic, version: 7, seed: current.seed.try_into().expect("legacy seed"), tick: current.tick,
            next_id: current.next_id, rng: current.rng, matches: current.matches.into_iter().map(Into::into).collect(),
            rows: current.rows.into_iter().map(legacy_row).collect(), stats: current.stats,
        };
        let bytes = bincode::serde::encode_to_vec(previous, bincode::config::legacy()).unwrap();
        let migrated = from_bytes(&bytes).expect("genuine v7 layout must remain readable");
        assert_eq!(migrated.stats[0].1.trained, 37);
        assert!(migrated.rows.iter().any(|row| row.building.is_some()));
        for building in migrated.rows.iter().filter_map(|row| row.building.as_ref()) {
            assert_eq!(building.repair_credit, [ZERO; 4]);
        }
    }

    #[test]
    fn version_eight_preserves_repair_payments_without_inventing_entry_orders() {
        let mut app = bevy_app::App::new();
        app.add_plugins(crate::SimPlugin);
        app.world_mut().resource_mut::<crate::CommandQueue>().0.push(crate::PlayerCommand::Join {
            player_id: 1, name: "Salama".into(), faction: Faction::Ayyubid, match_id: 1,
        });
        crate::step(app.world_mut());
        let credit = [saladin_sim::fx!("0.25"), saladin_sim::fx!("0.75"), ZERO, ZERO];
        for mut building in app.world_mut().query::<&mut Building>().iter_mut(app.world_mut()) {
            building.repair_credit = credit;
        }
        let current = snapshot(app.world_mut());
        let previous = LegacySaveWithStats {
            magic: current.magic, version: 8, seed: current.seed.try_into().expect("legacy seed"), tick: current.tick,
            next_id: current.next_id, rng: current.rng, matches: current.matches.into_iter().map(Into::into).collect(),
            rows: current.rows, stats: current.stats,
        };
        let bytes = bincode::serde::encode_to_vec(previous, bincode::config::legacy()).unwrap();
        let migrated = from_bytes(&bytes).expect("genuine v8 layout must remain readable");
        assert!(migrated.entries.is_empty());
        assert_eq!(migrated.rows.iter().find_map(|row| row.building.as_ref()).unwrap().repair_credit, credit);
    }
}
