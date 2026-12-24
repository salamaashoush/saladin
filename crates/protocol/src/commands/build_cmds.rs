use super::garrison_cmds::eject_all;
use super::{clamp_world, find_owned, spawn};
use crate::components::*;
use crate::{PathScratch, SimRng, WorldConfig};
use bevy_ecs::prelude::*;
use saladin_sim::*;
use std::collections::HashSet;

/// Population headroom for one more of `kind`. Queued units are charged at
/// ENQUEUE, and only OPERATIONAL structures grant housing — a hole in the
/// ground shelters nobody.
fn pop_room(world: &mut World, owner: u64, kind: UnitKind) -> bool {
    let mut bq = world.query::<(&Owner, &Building)>();
    let (mut cap, mut queued) = (0i32, 0i32);
    for (o, b) in bq.iter(world) {
        if o.0 != owner {
            continue;
        }
        if operational(b.state) {
            cap += building_def(b.kind).pop;
        }
        for i in 0..b.queue_len as usize {
            queued += UnitKind::from_u8(b.queue[i]).map_or(1, |k| unit_def(k).pop_cost);
        }
    }
    let mut uq = world.query::<(&Owner, &Unit)>();
    let pop: i32 = uq
        .iter(world)
        .filter(|(o, _)| o.0 == owner)
        .map(|(_, u)| unit_def(u.kind).pop_cost)
        .sum();
    pop + queued + unit_def(kind).pop_cost <= cap
}

/// Only workers raise buildings. ROLE, not `carry > 0`: a fishing skiff carries
/// more than a peasant and cannot reach a building site at all.
fn is_builder(kind: UnitKind) -> bool {
    unit_def(kind).builds()
}

/// The owner's lowest-`GameId` finished structure that trains `kind`. Raw ECS
/// iteration order differs between a live world and the same world restored
/// from a save (restore re-spawns sorted by id), so the pick is by id or it is
/// a desync waiting for someone to save.
fn lowest_trainer(world: &mut World, owner: u64, kind: UnitKind) -> Option<u64> {
    let mut q = world.query::<(&GameId, &Owner, &Building)>();
    q.iter(world)
        .filter(|(_, o, b)| {
            o.0 == owner && operational(b.state) && building_def(b.kind).trains.contains(&kind)
        })
        .map(|(g, _, _)| g.0)
        .min()
}

/// The legacy "train one of these somewhere" order: forwarded to the owner's
/// lowest-id operational hall, so production is per-building underneath while
/// every existing caller keeps working.
pub(crate) fn train(world: &mut World, owner: u64, kind: UnitKind) -> bool {
    let Some(building) = lowest_trainer(world, owner, kind) else { return false };
    train_at(world, owner, building, kind)
}

/// Queue `kind` at a NAMED building (prereq + pop + cost checked, paid up
/// front). The unit appears once the construction loop has worked the order
/// through the queue.
pub(crate) fn train_at(world: &mut World, owner: u64, building: u64, kind: UnitKind) -> bool {
    let def = unit_def(kind);
    // Faction exclusivity is a RULE, not a HUD filter. `BuildingDef.trains` is
    // the union of both rosters (it has to be — the discriminant is an index),
    // so without this the command layer happily queues a Mamluk for a Crusader
    // and the whole faction design is decoration a hand-built packet ignores.
    let faction = {
        let mut q = world.query::<&Player>();
        q.iter(world).find(|p| p.player_id == owner).map(|p| p.faction)
    };
    match faction {
        Some(f) if fields_unit(kind, f) => {}
        _ => return false,
    }
    let owned = super::owned_building_kinds(world, owner);
    if !has_prereq(&owned, def.requires) {
        return false;
    }
    let Some(be) = find_owned(world, owner, building) else { return false };
    let room = match world.get::<Building>(be) {
        Some(b) => {
            operational(b.state)
                && building_def(b.kind).trains.contains(&kind)
                && (b.queue_len as usize) < QUEUE_CAP
        }
        None => false,
    };
    if !room || !pop_room(world, owner, kind) {
        return false;
    }
    {
        let mut q = world.query::<&mut Player>();
        let Some(mut p) = q.iter_mut(world).find(|p| p.player_id == owner) else { return false };
        if !p.stock.can_afford(&def.cost) {
            return false;
        }
        p.stock.pay(&def.cost);
    }
    let Some(mut b) = world.get_mut::<Building>(be) else { return false };
    let slot = b.queue_len as usize;
    b.queue[slot] = kind as u8;
    b.queue_len += 1;
    true
}

/// Drop the LAST order in a building's queue and hand its cost back.
pub(crate) fn cancel_train(world: &mut World, owner: u64, building: u64) {
    let Some(be) = find_owned(world, owner, building) else { return };
    let kind = {
        let Some(mut b) = world.get_mut::<Building>(be) else { return };
        if b.queue_len == 0 {
            return;
        }
        b.queue_len -= 1;
        let k = UnitKind::from_u8(b.queue[b.queue_len as usize]);
        if b.queue_len == 0 {
            b.train_work = Fx::ZERO;
        }
        k
    };
    let Some(kind) = kind else { return };
    let cost = unit_def(kind).cost;
    let mut q = world.query::<&mut Player>();
    if let Some(mut p) = q.iter_mut(world).find(|p| p.player_id == owner) {
        p.stock.credit(&cost);
    }
}

/// Turn the head of a building's queue into a real unit: jittered beside the
/// hall's south edge, snapped onto passable ground, marching to the rally flag
/// when one was set away from the building. Called by the construction loop
/// once the order's training time is banked.
pub(crate) fn spawn_trained(world: &mut World, building: u64) -> bool {
    let Some(be) = find_by_id(world, building) else { return false };
    let Some(owner) = world.get::<Owner>(be).map(|o| o.0) else { return false };
    let Some(match_id) = world.get::<MatchId>(be).map(|m| m.0) else { return false };
    let Some(bpos) = world.get::<Pos>(be).map(|p| p.pos) else { return false };
    let (bkind, rally, kind) = {
        let Some(b) = world.get::<Building>(be) else { return false };
        if b.queue_len == 0 {
            return false;
        }
        let Some(kind) = UnitKind::from_u8(b.queue[0]) else { return false };
        (b.kind, b.rally, kind)
    };
    let fp = building_def(bkind).footprint;
    let (jx, jy) = {
        let mut rng = world.resource_mut::<SimRng>();
        ((rng.0.next_fx() - saladin_sim::fx!("0.5")) * Fx::from_num(2), rng.0.next_fx())
    };
    let raw_x = clamp_world(bpos.x + jx);
    let raw_y = clamp_world(bpos.y + Fx::from_num(fp) / Fx::from_num(2) + saladin_sim::fx!("0.8") + jy);
    let seed = world.resource::<WorldConfig>().seed;
    let (occ, gates) = super::occupancy_and_gates(world, false);
    let precise = worldgrid::world_grid(seed).channels().is_some();
    let passable = |tx: i32, ty: i32| {
        let k = tile_key(tx, ty);
        is_passable(seed, tx, ty) && !occ.contains(&k) && !gate_blocks(&gates, k, owner)
    };
    let afloat = unit_def(kind).afloat();
    let mut snap = if afloat {
        // A hull launches at its hall's berth or not at all. Snapping it onto
        // land instead would beach it forever: `movement` walks whatever path it
        // is handed and would never bring it back to water.
        match berth_of(seed, fp, bpos) {
            Some(b) => b,
            None => {
                pop_queue_head(world, be);
                let mut q = world.query::<&mut Player>();
                if let Some(mut p) = q.iter_mut(world).find(|p| p.player_id == owner) {
                    p.stock.credit(&unit_def(kind).cost);
                }
                return false;
            }
        }
    } else {
        let exits = keep_reach(bpos, &passable);
        if exits.is_empty() {
            return false;
        }
        nearest_passable_grid(&|x, y| exits.contains(&tile_key(x, y)), raw_x, raw_y)
    };
    if precise && !domain_point_passable(seed, unit_def(kind).domain, snap) {
        snap = V2::new(snap.x.floor() + fx!("0.5"), snap.y.floor() + fx!("0.5"));
        if !domain_point_passable(seed, unit_def(kind).domain, snap) {
            return false;
        }
    }
    let id = spawn::spawn_unit(world, owner, kind, snap, match_id, GatherState::Idle, 0);
    world.resource_mut::<crate::MatchStats>().of(owner).trained += 1;
    pop_queue_head(world, be);

    if afloat && unit_def(kind).carry > 0 {
        let school = {
            let body = water_region_at(seed, snap.x, snap.y);
            let mut nodes = world.query::<(&GameId, &Pos, &ResourceNode, &MatchId)>();
            nodes.iter(world)
                .filter(|(_, p, n, m)| m.0 == match_id && p.pos == rally
                    && n.res_type == ResourceType::Food && (n.remaining > 0 || n.regen > 0)
                    && body != u16::MAX && water_region_at(seed, p.pos.x, p.pos.y) == body)
                .map(|(id, _, _, _)| id.0).min()
        };
        if let Some(school) = school {
            super::unit_cmds::gather(world, owner, id, school);
            return true;
        }
        if rally == bpos {
            super::unit_cmds::assign_idle_gatherers_in(world, owner, Some(ResourceType::Food), Some(&[id]));
            return true;
        }
    }

    if (afloat && rally != bpos) || dist(rally, bpos) > saladin_sim::fx!("1.2") {
        let sailable = |tx: i32, ty: i32| is_sailable(seed, tx, ty);
        let path = {
            let mut scratch = world.resource_mut::<PathScratch>();
            if afloat {
                if sea_reachable(seed, snap, rally) {
                    if precise {
                        scratch.0.find_path_validated_in(
                            &sailable, &|_, _| Fx::ONE, snap.x, snap.y, rally.x, rally.y,
                            MAX_EXPANSIONS, Domain::Sea.smoothing(),
                            &|a, b| domain_segment_clear(seed, Domain::Sea, a, b),
                        )
                    } else {
                        scratch.0.find_path_costed_in(
                            &sailable, &|_, _| Fx::ONE, snap.x, snap.y, rally.x, rally.y,
                            MAX_EXPANSIONS, Domain::Sea.smoothing(),
                        )
                    }
                } else {
                    Vec::new()
                }
            } else if precise {
                scratch.0.find_path_validated_in(
                    &passable, &|x, y| move_cost_at(seed, x, y), snap.x, snap.y, rally.x, rally.y,
                    MAX_EXPANSIONS, Smoothing::Exact,
                    &|a, b| domain_segment_clear(seed, Domain::Land, a, b),
                )
            } else {
                scratch.0.find_path(&passable, snap.x, snap.y, rally.x, rally.y, MAX_EXPANSIONS)
            }
        };
        let mut q = world.query::<(&GameId, &mut Unit)>();
        if let Some((_, mut u)) = q.iter_mut(world).find(|(g, _)| g.0 == id) {
            // The flag is the ground this man is posted on. Without this his
            // home stays the hall door, so both leashes measure a rallied unit
            // against a building it was sent away from and it walks back to it
            // the moment it sees an enemy. A hull only takes the flag when it
            // can actually float to it — otherwise home is the berth.
            if !afloat || !path.is_empty() {
                u.home = rally;
            }
            if !path.is_empty() {
                u.target = path[0];
                u.path = path;
                u.path_idx = 0;
                u.has_target = true;
            }
        }
    }
    true
}

/// Drop the finished (or refused) order at the head of a queue and reset the
/// work clock. Leaving it in place would jam the hall forever, retrying the
/// same impossible spawn every tick.
fn pop_queue_head(world: &mut World, be: Entity) {
    let Some(mut b) = world.get_mut::<Building>(be) else { return };
    for i in 1..b.queue_len as usize {
        b.queue[i - 1] = b.queue[i];
    }
    b.queue_len = b.queue_len.saturating_sub(1);
    b.train_work = Fx::ZERO;
}

fn find_by_id(world: &mut World, id: u64) -> Option<Entity> {
    let mut q = world.query::<(Entity, &GameId)>();
    q.iter(world).find(|(_, g)| g.0 == id).map(|(e, _)| e)
}

pub(super) use saladin_sim::placement::keep_reach;

pub(crate) struct BuildContext {
    placement: PlacementContext,
    match_id: u64,
}

pub(crate) fn build_context(world: &World, owner: u64) -> Option<BuildContext> {
    let (stock, keep_id, match_id) = {
        let mut q = world.try_query::<(&Player, &MatchId)>()?;
        q.iter(world).find(|(p, _)| p.player_id == owner).map(|(p, m)| (p.stock, p.keep, m.0))?
    };
    let buildings = world.try_query::<(&GameId, &Pos, &Building, Option<&Owner>)>()
        .map(|mut q| q.iter(world).map(|(id, p, b, o)| PlacementBuilding {
            id: id.0, owner: o.map_or(0, |o| o.0), kind: b.kind, pos: p.pos, state: b.state,
        }).collect()).unwrap_or_default();
    let units = world.try_query::<(&GameId, &Pos, &Unit, Option<&Owner>)>()
        .map(|mut q| q.iter(world).map(|(id, p, u, o)| PlacementUnit {
            id: id.0, owner: o.map_or(0, |o| o.0), kind: u.kind, pos: p.pos,
            garrisoned: u.garrisoned_in != 0,
        }).collect()).unwrap_or_default();
    let nodes = world.try_query::<(&Pos, &ResourceNode)>()
        .map(|mut q| q.iter(world).map(|(p, _)| p.pos).collect()).unwrap_or_default();
    Some(BuildContext {
        placement: PlacementContext::new(PlacementSnapshot {
            seed: world.resource::<WorldConfig>().seed, owner, keep_id, stock, buildings, units, nodes,
        }),
        match_id,
    })
}

impl BuildContext {
    pub(crate) fn reach_set(&mut self) -> &HashSet<i32> {
        self.placement.reach_set()
    }

    pub(crate) fn check(&mut self, kind: BuildingKind, pos: V2) -> Result<(), PlaceError> {
        self.placement.plan(kind, pos, 0).map(|_| ())
    }

    pub(crate) fn wall_plan(&mut self, tiles: &[(i32, i32)]) -> Vec<Result<PlacementPlan, PlaceError>> {
        self.placement.wall_plan(tiles)
    }
}

fn commit_placement(world: &mut World, owner: u64, match_id: u64, plan: &PlacementPlan) -> Result<u64, PlaceError> {
    let def = building_def(plan.kind);
    {
        let mut q = world.query::<&mut Player>();
        let Some(mut player) = q.iter_mut(world).find(|p| p.player_id == owner) else {
            return Err(PlaceError::CannotAfford);
        };
        if !player.stock.can_afford(&def.cost) { return Err(PlaceError::CannotAfford); }
        player.stock.pay(&def.cost);
    }
    for &wall in &plan.absorbed_walls {
        raze_building(world, owner, wall, RazeCause::Absorbed);
    }
    for &(id, destination) in &plan.displaced_units {
        let Some(entity) = find_owned(world, owner, id) else { continue };
        if let Some(mut pos) = world.get_mut::<Pos>(entity) { pos.pos = destination; }
        if let Some(mut unit) = world.get_mut::<Unit>(entity) {
            unit.has_target = false;
            unit.path.clear();
            unit.path_idx = 0;
        }
    }
    let state = if def.build_time > Fx::ZERO { BuildState::Site } else { BuildState::Complete };
    let id = spawn::spawn_building(world, owner, plan.kind, plan.pos, match_id, state);
    if state == BuildState::Complete { finish_building(world, id); }
    if plan.facing % 4 != 0 {
        let yaw = saladin_sim::fx!("1.5707963") * Fx::from_num(plan.facing % 4);
        let mut q = world.query::<(&GameId, &mut Pos)>();
        if let Some((_, mut pos)) = q.iter_mut(world).find(|(g, _)| g.0 == id) { pos.facing = yaw; }
    }
    Ok(id)
}

/// Found `kind` at `pos` against an already-gathered context — the full
/// `check_build` rule set (buildable biome, node/building occupancy, waterside,
/// town radius, approach, prereqs, per-kind limit, cost). The cost is paid in
/// full up front and a SITE goes up: frail, inert, and worth raiding until a
/// peasant finishes it. `facing` = quarter turns; square footprints make
/// rotation purely visual, but it rides the command so every client renders the
/// same yaw.
///
/// Defense composition: a gate or tower placed on the player's OWN wall tile
/// absorbs that segment (full refund) instead of being refused — walls are a
/// canvas the other defense pieces slot into. A gate dropped into a wall run
/// also auto-orients its passage across the run.
///
/// `ctx` is updated in place on success, so a caller may keep probing.
pub(crate) fn build_with(
    world: &mut World,
    ctx: &mut BuildContext,
    owner: u64,
    kind: BuildingKind,
    pos: V2,
    facing: u8,
) -> Result<u64, PlaceError> {
    let plan = ctx.placement.plan(kind, pos, facing)?;
    let id = commit_placement(world, owner, ctx.match_id, &plan)?;
    ctx.placement.accept(&plan, Some(id));
    Ok(id)
}

/// What a structure gains the moment it is finished. A farm IS its field, and
/// sowing at COMPLETION rather than at siting is what makes completion a real
/// event: how BIG the harvest will be is the soil's business, how fast it comes
/// in is the crew's.
pub(crate) fn finish_building(world: &mut World, id: u64) {
    let Some(e) = find_by_id(world, id) else { return };
    let Some(kind) = world.get::<Building>(e).map(|b| b.kind) else { return };
    let def = building_def(kind);
    if def.min_fertility <= Fx::ZERO {
        return;
    }
    let sown = {
        let mut q = world.query::<&FieldOf>();
        q.iter(world).any(|f| f.0 == id)
    };
    if sown {
        return;
    }
    let Some(owner) = world.get::<Owner>(e).map(|o| o.0) else { return };
    let Some(match_id) = world.get::<MatchId>(e).map(|m| m.0) else { return };
    let Some(pos) = world.get::<Pos>(e).map(|p| p.pos) else { return };
    let seed = world.resource::<WorldConfig>().seed;
    let soil = saladin_sim::soil_quality(seed, def.footprint, pos.x, pos.y);
    spawn::spawn_field(world, owner, id, pos, saladin_sim::field_cap(soil), match_id);
}

/// One-shot placement: gather the context, found one site, put the named
/// peasants on it.
pub(crate) fn build(
    world: &mut World,
    owner: u64,
    kind: BuildingKind,
    pos: V2,
    facing: u8,
    builders: &[u64],
) -> Result<u64, PlaceError> {
    let Some(mut ctx) = build_context(world, owner) else { return Err(PlaceError::CannotAfford) };
    let id = build_with(world, &mut ctx, owner, kind, pos, facing)?;
    assign_builders(world, owner, id, builders);
    Ok(id)
}

/// Put `units` to work on `site`. Ownership-checked per unit; one that is not
/// the caller's, not a carrier, or already sheltered is skipped.
pub(crate) fn assign_builders(world: &mut World, owner: u64, site: u64, units: &[u64]) {
    for &u in units {
        repair(world, owner, u, site);
    }
}

/// Send a peasant to work on one of the caller's structures. ONE command covers
/// founding labour, repair labour and upgrade labour — they are the same loop,
/// and `job_site` survives the retargeting that clears `target_node`.
pub(crate) fn repair(world: &mut World, owner: u64, unit: u64, building: u64) -> bool {
    let Some(host) = find_owned(world, owner, building) else { return false };
    if world.get::<Building>(host).is_none_or(|b| b.hp <= 0)
        || world.get::<crate::components::Despawn>(host).is_some() {
        return false;
    }
    let Some(ue) = find_owned(world, owner, unit) else { return false };
    let ok = match world.get::<Unit>(ue) {
        Some(u) => u.hp > 0 && u.garrisoned_in == 0 && is_builder(u.kind),
        None => false,
    };
    if !ok {
        return false;
    }
    world.entity_mut(ue).remove::<(EnterTarget, PendingRoute)>();
    if let Some(mut u) = world.get_mut::<Unit>(ue) {
        u.gather_state = if u.carrying > 0 { GatherState::ToStockpile } else { GatherState::Constructing };
        u.job_site = building;
        u.target_node = 0;
        u.attack_target = 0;
        u.has_target = false;
        u.order = ORDER_NONE;
    }
    true
}

/// Abandon an unfinished site: the labour already sunk into it is gone, the
/// rest of the cost comes back, and the crew looks for other work.
pub(crate) fn cancel_site(world: &mut World, owner: u64, building: u64) {
    let Some(e) = find_owned(world, owner, building) else { return };
    if world.get::<Building>(e).is_none_or(|b| b.state != BuildState::Site) {
        return;
    }
    raze_building(world, owner, building, RazeCause::Cancelled);
}

/// Raise a structure into what it becomes. The entity keeps its GameId, owner,
/// garrison, rally and facing — which is why `Player::keep` and the defeat
/// check need no special case, and why the tower keeps FIRING while it rises.
pub(crate) fn upgrade_building(world: &mut World, owner: u64, building: u64) -> bool {
    let Some(e) = find_owned(world, owner, building) else { return false };
    let Some(b) = world.get::<Building>(e).copied() else { return false };
    if b.state != BuildState::Complete {
        return false;
    }
    let def = building_def(b.kind);
    let Some(target) = def.upgrades_to else { return false };
    {
        let mut q = world.query::<&mut Player>();
        let Some(mut p) = q.iter_mut(world).find(|p| p.player_id == owner) else { return false };
        if !p.stock.can_afford(&def.upgrade_cost) {
            return false;
        }
        p.stock.pay(&def.upgrade_cost);
    }
    if let Some(mut b) = world.get_mut::<Building>(e) {
        b.state = BuildState::Upgrading;
        b.target_kind = target;
        b.work = Fx::ZERO;
    }
    true
}

/// Batched wall placement for a dragged line: founds every affordable, valid
/// Wall tile and skips the rest silently.
///
/// The anchor set is snapshotted ONCE. Letting each placed segment extend it
/// turned a 120-tile drag into a 115-tile reach against a TOWN_RADIUS of 28 —
/// the only spatial containment rule in the game, bought for a few wood a tile.
pub(crate) fn place_wall(world: &mut World, owner: u64, tiles: &[(i32, i32)], builders: &[u64]) {
    let Some(mut ctx) = build_context(world, owner) else { return };
    let plans = ctx.placement.wall_plan(tiles);
    let mut first = None;
    for plan in plans.into_iter().flatten() {
        let Ok(id) = commit_placement(world, owner, ctx.match_id, &plan) else { break };
        first.get_or_insert(id);
    }
    if let Some(first) = first {
        assign_builders(world, owner, first, builders);
    }
}

/// Why a structure left the map. The refund policy is a property of the CAUSE,
/// so every voluntary route out of the world funnels through one place. A
/// structure KILLED in combat is razed by the combat loop's own deferred
/// despawn — it refunds nothing, which is the whole point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RazeCause {
    /// Torn down on purpose: half the cost back, scaled by what still stands.
    Demolished,
    /// Overbuilt by a composing defense piece: paid for once, refunded in full.
    Absorbed,
    /// A site abandoned before it rose: the unspent remainder comes back.
    Cancelled,
}

/// The single exit: refund by cause, hand back the production queue, return the
/// garrison to the field, release the crew, despawn.
pub(crate) fn raze_building(world: &mut World, owner: u64, id: u64, cause: RazeCause) {
    let Some(e) = find_owned(world, owner, id) else { return };
    let Some(b) = world.get::<Building>(e).copied() else { return };
    let def = building_def(b.kind);
    let mut refund = match cause {
        RazeCause::Demolished => demolish_refund(&def.cost, b.hp, def.max_hp),
        RazeCause::Absorbed => def.cost,
        RazeCause::Cancelled => cancel_refund(&def.cost, b.work),
    };
    for i in 0..b.queue_len as usize {
        if let Some(kind) = UnitKind::from_u8(b.queue[i]) {
            let c = unit_def(kind).cost;
            refund = ResourceCost::new(
                refund.wood + c.wood,
                refund.stone + c.stone,
                refund.food + c.food,
                refund.gold + c.gold,
            );
        }
    }
    if refund != ResourceCost::ZERO {
        let mut q = world.query::<&mut Player>();
        if let Some(mut p) = q.iter_mut(world).find(|p| p.player_id == owner) {
            p.stock.credit(&refund);
        }
    }
    eject_all(world, id);
    release_crew(world, id);
    world.despawn(e);
}

/// Take every builder off `site` — it is finished, gone, or needs no more work.
pub(crate) fn release_crew(world: &mut World, site: u64) {
    let mut q = world.query::<&mut Unit>();
    for mut u in q.iter_mut(world) {
        if u.job_site == site {
            u.job_site = 0;
            if u.gather_state == GatherState::Constructing {
                u.gather_state = GatherState::Idle;
                u.has_target = false;
            }
        }
    }
}

/// Tear down an owned building (never the Keep): an unfinished site hands back
/// its unspent remainder, a standing one half its cost scaled by health.
pub(crate) fn demolish(world: &mut World, owner: u64, building: u64) {
    let Some(e) = find_owned(world, owner, building) else { return };
    let Some(b) = world.get::<Building>(e).copied() else { return };
    if b.kind == BuildingKind::Keep {
        return;
    }
    let cause =
        if b.state == BuildState::Site { RazeCause::Cancelled } else { RazeCause::Demolished };
    raze_building(world, owner, building, cause);
}

/// Move a building's rally flag. Trained units march there on spawn.
pub(crate) fn set_rally(world: &mut World, owner: u64, building: u64, target: V2) {
    let Some(e) = find_owned(world, owner, building) else { return };
    if let Some(mut b) = world.get_mut::<Building>(e) {
        b.rally = V2::new(clamp_world(target.x), clamp_world(target.y));
    }
}
