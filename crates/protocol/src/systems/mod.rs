use crate::components::*;
use crate::{GameIndex, MatchStatuses, SimSchedule, SimSet, StateHash, Tick, every};
use bevy_app::prelude::*;
use bevy_ecs::prelude::*;

mod ai_brain;
mod combat;
mod construction;
mod economy;
mod gather;
pub(crate) use gather::{node_domain, node_reach, reachable as resource_reachable, workable};
mod movement;
mod research;
mod separation;

/// Register every simulation system on `SimSchedule`, fully chained so parallel
/// execution can't reorder mutations between clients. Sub-rate systems gate on
/// the tick counter (base tick = 50 ms): gather/combat @200 ms (every 4),
/// brain/research @1 s (every 20), economy @2 s (every 40).
pub fn register(app: &mut App) {
    app.init_resource::<combat::CombatScratch>();
    app.init_resource::<separation::SepScratch>();
    app.add_systems(
        SimSchedule,
        (
            crate::commands::apply_commands.in_set(SimSet::Index),
            advance_tick.in_set(SimSet::Index),
            // the index is only read by gather (every 4 ticks) — rebuild on its cadence
            maintain_index.in_set(SimSet::Index).run_if(every(4)),
            maintain_match_statuses.in_set(SimSet::Index),
            crate::commands::advance_entries.in_set(SimSet::Movement),
            movement::movement.in_set(SimSet::Movement),
            separation::separation.in_set(SimSet::Movement).run_if(every(2)),
            gather::gather.in_set(SimSet::Gather).run_if(every(4)),
            construction::construction.in_set(SimSet::Gather).run_if(every(4)),
            combat::combat.in_set(SimSet::Combat).run_if(every(4)),
            reap_orphan_fields.in_set(SimSet::Combat).run_if(every(4)),
            economy::economy.in_set(SimSet::Economy).run_if(every(40)),
            research::research.in_set(SimSet::Research).run_if(every(20)),
            ai_brain::ai_brain.in_set(SimSet::Brain).run_if(every(20)),
            state_hash.in_set(SimSet::Cleanup),
        )
            .chain(),
    );
}

fn advance_tick(mut tick: ResMut<Tick>) {
    tick.0 += 1;
}

/// A farm's standing crop belongs to the farm. Razing one takes its field with
/// it, whether the building was demolished, burned down or wiped with its
/// owner — one reaper covers every route instead of three call sites.
fn reap_orphan_fields(
    mut commands: Commands,
    fields: Query<(Entity, &FieldOf)>,
    buildings: Query<&GameId, With<Building>>,
) {
    if fields.is_empty() {
        return;
    }
    let alive: bevy_platform::collections::HashSet<u64> = buildings.iter().map(|g| g.0).collect();
    for (e, f) in &fields {
        if !alive.contains(&f.0) {
            commands.entity(e).despawn();
        }
    }
}

/// Rebuild the `GameId → Entity` index each tick. O(N) but deterministic and
/// simple; replace with incremental maintenance once entity counts demand it.
fn maintain_index(q: Query<(Entity, &GameId)>, mut index: ResMut<GameIndex>) {
    index.0.clear();
    for (e, id) in &q {
        index.0.insert(id.0, e);
    }
}

/// Rebuild the `match_id → status` snapshot so the sub-rate systems can skip
/// entities in Paused/Ended matches without querying `MatchInfo` per row.
fn maintain_match_statuses(q: Query<&MatchInfo>, mut statuses: ResMut<MatchStatuses>) {
    statuses.0.clear();
    for m in &q {
        statuses.0.insert(m.match_id, m.status);
    }
}

/// Per-row digest. FNV-1a mixes one BYTE at a time, which was affordable while
/// a unit contributed five fields; at thirty-five fields x 20k units it was
/// 5.6M byte-mixes a tick. This does the same job in one multiply-xorshift per
/// field. The hash VALUE is not stable across builds and never needs to be —
/// the only invariant is that every peer computes the same one.
#[derive(Default)]
struct RowHash(u64);

impl RowHash {
    #[inline]
    fn w(&mut self, v: u64) {
        let mut x = v ^ self.0;
        x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
        x ^= x >> 33;
        x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        self.0 = x ^ (x >> 29);
    }

    #[inline]
    fn fx(&mut self, v: saladin_sim::Fx) {
        self.w(v.to_bits() as u64);
    }

    #[inline]
    fn v2(&mut self, v: saladin_sim::V2) {
        self.fx(v.x);
        self.fx(v.y);
    }

    fn text(&mut self, value: &str) {
        self.w(value.len() as u64);
        for byte in value.bytes() { self.w(byte as u64); }
    }
}

/// Fold the whole simulation state into one checksum, compared across the
/// lockstep group at completed-tick checkpoints. Each row hashes to
/// its own digest and the digests COMBINE COMMUTATIVELY (a sum of well-mixed
/// per-row hashes), so no sort or collection is needed — O(N), zero allocation,
/// independent of ECS iteration order by construction.
/// Results-only MatchStats, presentation events and derived caches are excluded;
/// save-resume equality depends on gameplay authority, not those summaries.
#[allow(clippy::type_complexity)]
fn state_hash(
    mut hash: ResMut<StateHash>,
    state: (Res<Tick>, Res<crate::WorldConfig>, Res<crate::NextEntityId>, Res<crate::SimRng>),
    matches: Query<&MatchInfo>,
    q: Query<(
        &GameId,
        Option<&Owner>,
        Option<&MatchId>,
        Option<&Pos>,
        Option<&Unit>,
        Option<&Building>,
        Option<&ResourceNode>,
        Option<&Crop>,
        Option<&FieldOf>,
        Option<&Player>,
        Option<&Bot>,
        Option<&Research>,
        (Option<&EnterTarget>, Option<&PendingRoute>, Option<&GrowthCredit>, Has<crate::components::Despawn>),
    )>,
) {
    let mut global = RowHash::default();
    global.w(2);
    global.w(state.0.0);
    global.w(state.1.seed as u64);
    global.w(state.2.0);
    global.w(state.3.0.state() as u64);
    let mut acc = global.0;
    for m in &matches {
        let mut f = RowHash::default();
        f.w(1); f.w(m.match_id); f.text(&m.name); f.w(m.host);
        f.w(m.status as u64); f.w(m.seed as u64);
        acc = acc.wrapping_add(f.0.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    }
    for (id, owner, mid, pos, unit, bld, node, crop, field, player, bot, research, (entry, pending, growth, despawn)) in &q {
        let mut f = RowHash::default();
        f.w(0);
        f.w(id.0);
        f.w(owner.is_some() as u64 | (mid.is_some() as u64) << 1
            | (pos.is_some() as u64) << 2 | (unit.is_some() as u64) << 3
            | (bld.is_some() as u64) << 4 | (node.is_some() as u64) << 5
            | (crop.is_some() as u64) << 6 | (field.is_some() as u64) << 7
            | (player.is_some() as u64) << 8 | (bot.is_some() as u64) << 9
            | (research.is_some() as u64) << 10 | (despawn as u64) << 11 | (entry.is_some() as u64) << 12 | (pending.is_some() as u64) << 13 | (growth.is_some() as u64) << 14);
        if let Some(growth) = growth { f.fx(growth.0); }
        if let Some(pending) = pending { f.w(pending.goal.x.to_bits() as u64); f.w(pending.goal.y.to_bits() as u64); f.w(pending.retry_at); f.w(pending.attempt as u64); }
        if let Some(entry) = entry { f.w(entry.host); f.w(entry.retry_at); f.w(entry.attempt as u64); }
        if let Some(owner) = owner { f.w(owner.0); }
        if let Some(mid) = mid { f.w(mid.0); }
        if let Some(field) = field { f.w(field.0); }
        if let Some(p) = pos {
            f.v2(p.pos);
            f.fx(p.facing);
        }
        // EVERY field a system writes belongs here. The combat/morale/order
        // layer was invisible until now: a peer could rout, garrison or
        // re-target differently and the hash still matched, so the desync only
        // surfaced ticks later as drifted positions — by then unrecoverable.
        // The narrow fields are packed into words so thirty-odd of them cost a
        // handful of mixes.
        if let Some(u) = unit {
            f.w(u.hp as u32 as u64 | (u.carrying as u32 as u64) << 32);
            f.w(u.gather_state as u64
                | (u.carry_type as u64) << 8
                | (u.stance as u64) << 16
                | (u.has_target as u64) << 24
                | (u.routing as u64) << 32
                | (u.heading as u64) << 40
                | (u.order as u64) << 48
                | (u.engage_slot as u64) << 56);
            f.w(u.charge_cd as u32 as u64 | (u.rally_cd as u32 as u64) << 32);
            f.w(u.attack_cd as u32 as u64 | (u.kind as u64) << 32);
            f.w(u.job_site);
            f.w(u.target_node);
            f.w(u.attack_target);
            f.w(u.garrisoned_in);
            // `speed` is a column pace while a group order is running, so it is
            // live sim state, not a copy of the unit table
            f.fx(u.speed);
            f.fx(u.harvest_timer);
            f.fx(u.morale);
            f.fx(u.setup_timer);
            f.fx(u.ration);
            f.fx(u.foraged_food);
            f.v2(u.target);
            f.v2(u.home);
            f.v2(u.order_target);
            f.v2(u.anchor);
            f.w(u.path_idx as u64 | (u.path.len() as u64) << 32);
            for point in &u.path { f.v2(*point); }
        }
        if let Some(b) = bld {
            f.w(b.hp as u32 as u64 | (b.builders as u32 as u64) << 32);
            // what an upgrade is becoming, and where its output walks: both are
            // command-driven sim state, so both are desyncs waiting to happen
            f.w(b.kind as u64
                | (b.state as u64) << 8
                | (b.target_kind as u64) << 16
                | (b.queue_len as u64) << 24);
            f.fx(b.cooldown);
            f.fx(b.work);
            f.fx(b.train_work);
            for credit in b.repair_credit { f.fx(credit); }
            f.v2(b.rally);
            for k in &b.queue {
                f.w(*k as u64);
            }
        }
        if let Some(n) = node {
            f.w(n.res_type as u64);
            f.w(n.remaining as u64);
            // cap and regen VARY per field (the soil sets them at sowing) and
            // were invisible here: two peers could disagree about a farm's
            // yield and pass the desync check until the drift leaked into
            // `remaining` minutes later.
            f.w(n.cap as u32 as u64 | (n.regen as u32 as u64) << 32);
        }
        if let Some(c) = crop {
            f.w(c.ripe as u64 | (c.standing as u32 as u64) << 32);
        }
        // the stockpile, the tech tree and research progress ARE sim state: a
        // desync in any of them was invisible while this query demanded a Pos
        if let Some(p) = player {
            f.w(p.player_id); f.text(&p.name); f.w(p.keep);
            f.w(p.faction as u64 | (p.color as u64) << 8 | (p.online as u64) << 16 | (p.slot as u64) << 24);
            f.w(p.stock.wood as u32 as u64 | (p.stock.stone as u32 as u64) << 32);
            f.w(p.stock.food as u32 as u64 | (p.stock.gold as u32 as u64) << 32);
            f.w(p.tech_mask);
            f.w(p.hunger as u32 as u64 | (p.defeated as u64) << 32);
            f.fx(p.food_credit);
        }
        if let Some(b) = bot {
            f.w(b.host); f.w(b.scout_id);
            f.w(b.difficulty as u64 | (b.phase as u64) << 8 | (b.famine as u64) << 16);
            f.fx(b.decision_cd); f.fx(b.wave_timer); f.fx(b.threat_timer); f.fx(b.waterside_cd);
            f.w(b.wave_launched as u32 as u64);
        }
        if let Some(r) = research {
            f.w(r.owner);
            f.w(r.tech as u64 | (r.done as u64) << 8);
            f.fx(r.progress);
        }
        // golden-ratio mix before the commutative sum so weak per-row deltas
        // can't cancel each other out
        acc = acc.wrapping_add(f.0.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    }
    hash.0 = acc;
}

#[cfg(test)]
mod hash_tests {
    use super::*;
    use crate::{CommandQueue, NextEntityId, PlayerCommand, SimPlugin, SimRng, WorldConfig, step};
    use saladin_sim::{AiDifficulty, Faction, Fx, ResourceType, UnitKind, V2};

    fn fixture() -> App {
        let mut app = App::new(); app.add_plugins(SimPlugin); app.finish(); app.cleanup();
        app.world_mut().resource_mut::<CommandQueue>().0.extend([
            PlayerCommand::Join { player_id: 1, name: "Salama".into(), faction: Faction::Ayyubid, match_id: 1 },
            PlayerCommand::AddAi { player_id: 1000, host: 1, difficulty: AiDifficulty::Hard, faction: Faction::Crusader, match_id: 1 },
        ]);
        step(app.world_mut());
        app.world_mut().spawn((GameId(900), MatchId(1), Pos { pos: V2::ZERO, facing: Fx::ZERO },
            ResourceNode::renewable(ResourceType::Food, 100, 100, 2), FieldOf(10), Crop::default()));
        app.world_mut().spawn((GameId(901), MatchId(1), Research { owner: 1, tech: 0, progress: Fx::ZERO, done: false }));
        let world = app.world_mut();
        let mut units = world.query::<&mut Unit>();
        for mut unit in units.iter_mut(world) { unit.path = vec![V2::ZERO, V2::new(Fx::ONE, Fx::ZERO), V2::new(Fx::ONE, Fx::ONE)]; }
        app.add_systems(Update, state_hash);
        app.update();
        app
    }

    fn mutate<T: Component<Mutability = bevy_ecs::component::Mutable>>(world: &mut World, change: impl FnOnce(&mut T)) {
        let mut query = world.query::<&mut T>();
        change(&mut query.iter_mut(world).next().unwrap());
    }

    #[test]
    fn the_checksum_sees_gameplay_authorities_before_their_effects_propagate() {
        let changes: &[(&str, fn(&mut World))] = &[
            ("owner", |w| mutate::<Owner>(w, |v| v.0 += 1)),
            ("match membership", |w| mutate::<MatchId>(w, |v| v.0 += 1)),
            ("field producer", |w| mutate::<FieldOf>(w, |v| v.0 += 1)),
            ("unit kind", |w| mutate::<Unit>(w, |v| v.kind = UnitKind::Spearman)),
            ("route interior", |w| mutate::<Unit>(w, |v| v.path[1].x += Fx::ONE)),
            ("bot timing", |w| mutate::<Bot>(w, |v| v.decision_cd += Fx::ONE)),
            ("bot authority", |w| mutate::<Bot>(w, |v| v.host += 1)),
            ("player identity", |w| mutate::<Player>(w, |v| v.player_id += 1)),
            ("player allegiance", |w| mutate::<Player>(w, |v| v.faction = if v.faction == Faction::Ayyubid { Faction::Crusader } else { Faction::Ayyubid })),
            ("player keep", |w| mutate::<Player>(w, |v| v.keep += 1)),
            ("match lifecycle", |w| mutate::<MatchInfo>(w, |v| v.status = saladin_sim::MatchStatus::Paused)),
            ("resource kind", |w| mutate::<ResourceNode>(w, |v| v.res_type = ResourceType::Gold)),
            ("research owner", |w| mutate::<Research>(w, |v| v.owner += 1)),
            ("tick", |w| w.resource_mut::<Tick>().0 += 1),
            ("entity allocator", |w| w.resource_mut::<NextEntityId>().0 += 1),
            ("random stream", |w| { w.resource_mut::<SimRng>().0.next_u32(); }),
            ("world seed", |w| w.resource_mut::<WorldConfig>().seed += 1),
        ];
        for &(name, change) in changes {
            let mut app = fixture();
            let before = app.world().resource::<StateHash>().0;
            change(app.world_mut()); app.update();
            assert_ne!(before, app.world().resource::<StateHash>().0, "the checksum ignored {name}");
        }
    }

    #[test]
    fn results_only_statistics_do_not_change_the_gameplay_checksum() {
        let mut app = fixture();
        let before = app.world().resource::<StateHash>().0;
        app.world_mut().resource_mut::<crate::MatchStats>().of(1).trained += 1;
        app.update();
        assert_eq!(before, app.world().resource::<StateHash>().0);
    }
}
