use std::collections::HashSet;
use std::sync::Arc;

use crate::{
    BUILD_RANGE, BuildState, BuildingKind, Fx, Occupant, PlaceError, Stockpile, TOWN_RADIUS,
    UnitKind, V2, WORLD_SIZE, building_def, check_build, composes_with_walls, dist2,
    footprint_center, footprint_tiles, gate_blocks, is_passable, nearest_passable_grid,
    occupancy_set, operational, tile_key, town_reach, unit_def,
};

const DIRECTIONS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const TOWN_REACH_BUDGET: usize = 32768;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacementBuilding {
    pub id: u64,
    pub owner: u64,
    pub kind: BuildingKind,
    pub pos: V2,
    pub state: BuildState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacementUnit {
    pub id: u64,
    pub owner: u64,
    pub kind: UnitKind,
    pub pos: V2,
    pub garrisoned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacementSnapshot {
    pub seed: u64,
    pub owner: u64,
    pub keep_id: u64,
    pub stock: Stockpile,
    pub buildings: Vec<PlacementBuilding>,
    pub units: Vec<PlacementUnit>,
    pub nodes: Vec<V2>,
}

impl PlacementSnapshot {
    pub fn normalize(&mut self) {
        self.buildings.sort_by_key(|b| b.id);
        self.units.sort_by_key(|u| u.id);
        self.nodes.sort_by_key(|p| (p.x, p.y));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BuildingIdentity {
    Existing(u64),
    Planned(u64),
}

#[derive(Clone)]
struct BuildingRow {
    identity: BuildingIdentity,
    owner: u64,
    kind: BuildingKind,
    pos: V2,
    state: BuildState,
}

#[derive(Clone)]
enum ReachChange {
    Unchanged,
    Remove,
    Replace(Arc<HashSet<i32>>),
    Opened,
}

#[derive(Clone)]
pub struct PlacementPlan {
    pub kind: BuildingKind,
    pub pos: V2,
    pub facing: u8,
    pub absorbed_walls: Vec<u64>,
    pub displaced_units: Vec<(u64, V2)>,
    footprint: Vec<i32>,
    absorbed: Vec<BuildingIdentity>,
    reach_change: ReachChange,
    depot_changes: Vec<(BuildingIdentity, ReachChange)>,
    revision: u64,
}

#[derive(Clone)]
pub struct PlacementContext {
    source: PlacementSnapshot,
    buildings: Vec<BuildingRow>,
    units: Vec<PlacementUnit>,
    foreign_occupied: Arc<HashSet<i32>>,
    occupied: Arc<HashSet<i32>>,
    walk_occupied: Arc<HashSet<i32>>,
    wall_keys: Arc<HashSet<i32>>,
    gates: Vec<(i32, u64)>,
    own: Vec<V2>,
    owned_kinds: HashSet<BuildingKind>,
    counts: [i32; BuildingKind::ALL.len()],
    stock: Stockpile,
    keep: Option<V2>,
    builder_reach: Arc<HashSet<i32>>,
    builder_reach_dirty: bool,
    has_hands: bool,
    keep_reach: Option<Arc<HashSet<i32>>>,
    depot_reaches: Vec<(BuildingIdentity, Arc<HashSet<i32>>)>,
    frozen_anchors: Option<Vec<V2>>,
    revision: u64,
    next_planned: u64,
}

pub fn keep_reach<W: Fn(i32, i32) -> bool>(keep: V2, walkable: &W) -> HashSet<i32> {
    let margin = TOWN_RADIUS.ceil().to_num::<i32>() * 2;
    let (kx, ky) = (keep.x.to_num::<i32>(), keep.y.to_num::<i32>());
    let inside = |x: i32, y: i32| {
        x >= 0
            && y >= 0
            && x < WORLD_SIZE
            && y < WORLD_SIZE
            && (x - kx).abs() <= margin
            && (y - ky).abs() <= margin
    };
    let mut seen = HashSet::new();
    let mut queue = Vec::new();
    let mut largest = HashSet::new();
    for dy in -3..=3 {
        for dx in -3..=3 {
            let (x, y) = (kx + dx, ky + dy);
            if !inside(x, y) || !walkable(x, y) || !seen.insert(tile_key(x, y)) {
                continue;
            }
            queue.clear();
            queue.push((x, y));
            let mut head = 0;
            while head < queue.len() {
                let (x, y) = queue[head];
                head += 1;
                for (dx, dy) in DIRECTIONS {
                    let (nx, ny) = (x + dx, y + dy);
                    if inside(nx, ny) && walkable(nx, ny) && seen.insert(tile_key(nx, ny)) {
                        queue.push((nx, ny));
                    }
                }
            }
            if queue.len() > largest.len() {
                largest.clear();
                largest.extend(queue.iter().map(|&(x, y)| tile_key(x, y)));
            }
        }
    }
    largest
}

impl PlacementContext {
    pub fn new(mut source: PlacementSnapshot) -> Self {
        source.normalize();
        let buildings = source
            .buildings
            .iter()
            .map(|b| BuildingRow {
                identity: BuildingIdentity::Existing(b.id),
                owner: b.owner,
                kind: b.kind,
                pos: b.pos,
                state: b.state,
            })
            .collect();
        let mut context = Self {
            units: source.units.iter().filter(|u| u.owner == source.owner).cloned().collect(),
            foreign_occupied: Arc::new(source.units.iter()
                .filter(|u| u.owner != source.owner && !u.garrisoned && !unit_def(u.kind).afloat())
                .map(|u| tile_key(u.pos.x.to_num(), u.pos.y.to_num())).collect()),
            stock: source.stock,
            source,
            buildings,
            occupied: Arc::default(),
            walk_occupied: Arc::default(),
            wall_keys: Arc::default(),
            gates: Vec::new(),
            own: Vec::new(),
            owned_kinds: HashSet::new(),
            counts: [0; BuildingKind::ALL.len()],
            keep: None,
            builder_reach: Arc::default(),
            builder_reach_dirty: true,
            has_hands: false,
            keep_reach: None,
            depot_reaches: Vec::new(),
            frozen_anchors: None,
            revision: 0,
            next_planned: 0,
        };
        context.rebuild_ground();
        context.refresh_builder_reach();
        context
    }

    pub fn matches(&self, snapshot: &PlacementSnapshot) -> bool {
        self.revision == 0 && self.source == *snapshot
    }

    pub fn refresh(&mut self, snapshot: PlacementSnapshot) {
        let mut next = Self::new(snapshot);
        if self.source.seed == next.source.seed
            && self.source.owner == next.source.owner
            && self.keep == next.keep
            && self.walk_occupied == next.walk_occupied
            && self.gates == next.gates
        {
            next.keep_reach = self.keep_reach.clone();
        }
        *self = next;
    }

    pub fn stock(&self) -> Stockpile {
        self.stock
    }

    pub fn reach_set(&mut self) -> &HashSet<i32> {
        self.refresh_builder_reach();
        &self.builder_reach
    }

    fn walkable(&self, x: i32, y: i32) -> bool {
        let key = tile_key(x, y);
        is_passable(self.source.seed, x, y)
            && !self.walk_occupied.contains(&key)
            && !gate_blocks(&self.gates, key, self.source.owner)
    }

    fn rebuild_ground(&mut self) {
        let occupants: Vec<_> = self
            .buildings
            .iter()
            .map(|b| Occupant {
                kind: b.kind,
                pos: b.pos,
            })
            .collect();
        let mut occupied = occupancy_set(&occupants, true);
        occupied.extend(
            self.source
                .nodes
                .iter()
                .map(|p| tile_key(p.x.to_num(), p.y.to_num())),
        );
        self.occupied = Arc::new(occupied);
        self.walk_occupied = Arc::new(occupancy_set(&occupants, false));
        self.rebuild_metadata();
    }

    fn rebuild_metadata(&mut self) {
        self.gates = self
            .buildings
            .iter()
            .filter(|b| building_def(b.kind).passable && operational(b.state))
            .map(|b| (tile_key(b.pos.x.to_num(), b.pos.y.to_num()), b.owner))
            .collect();
        self.gates.sort_unstable();
        self.own.clear();
        self.owned_kinds.clear();
        self.counts.fill(0);
        let mut walls = HashSet::new();
        for b in self
            .buildings
            .iter()
            .filter(|b| b.owner == self.source.owner)
        {
            self.own.push(b.pos);
            self.counts[b.kind as usize] += 1;
            if operational(b.state) {
                self.owned_kinds.insert(b.kind);
            }
            if b.kind == BuildingKind::Wall {
                walls.insert(tile_key(b.pos.x.to_num(), b.pos.y.to_num()));
            }
        }
        self.wall_keys = Arc::new(walls);
        self.keep = self
            .buildings
            .iter()
            .find(|b| {
                b.identity == BuildingIdentity::Existing(self.source.keep_id)
                    && self.source.keep_id != 0
            })
            .or_else(|| {
                self.buildings
                    .iter()
                    .find(|b| b.owner == self.source.owner && b.kind == BuildingKind::Keep)
            })
            .map(|b| b.pos);
    }

    fn refresh_builder_reach(&mut self) {
        if !self.builder_reach_dirty {
            return;
        }
        let hands: Vec<_> = self
            .units
            .iter()
            .filter(|u| !u.garrisoned && unit_def(u.kind).builds())
            .map(|u| u.pos)
            .collect();
        self.has_hands = !hands.is_empty();
        self.builder_reach = Arc::new(town_reach(
            |x, y| self.walkable(x, y),
            &hands,
            self.frozen_anchors.as_deref().unwrap_or(&self.own),
            TOWN_REACH_BUDGET,
        ));
        self.builder_reach_dirty = false;
    }

    fn baseline_reach(&mut self) -> Arc<HashSet<i32>> {
        if self.keep_reach.is_none() {
            self.keep_reach = Some(Arc::new(
                self.keep
                    .map(|keep| keep_reach(keep, &|x, y| self.walkable(x, y)))
                    .unwrap_or_default(),
            ));
        }
        self.keep_reach.as_ref().unwrap().clone()
    }

    fn collar_preserves(&self, footprint: &[i32], before: &HashSet<i32>) -> bool {
        self.collar_preserves_at(self.keep, footprint, before)
    }

    fn collar_preserves_at(&self, anchor: Option<V2>, footprint: &[i32], before: &HashSet<i32>) -> bool {
        if !footprint.iter().any(|k| before.contains(k)) {
            return true;
        }
        let Some(keep) = anchor else { return true };
        let (kx, ky) = (keep.x.to_num::<i32>(), keep.y.to_num::<i32>());
        if !(-3..=3).any(|dy| {
            (-3..=3).any(|dx| {
                let key = tile_key(kx + dx, ky + dy);
                before.contains(&key) && !footprint.contains(&key)
            })
        }) {
            return false;
        }
        let min_x = footprint.iter().map(|k| k % WORLD_SIZE).min().unwrap() - 1;
        let max_x = footprint.iter().map(|k| k % WORLD_SIZE).max().unwrap() + 1;
        let min_y = footprint.iter().map(|k| k / WORLD_SIZE).min().unwrap() - 1;
        let max_y = footprint.iter().map(|k| k / WORLD_SIZE).max().unwrap() + 1;
        let mut boundary = Vec::new();
        for &key in footprint {
            for (dx, dy) in DIRECTIONS {
                let (x, y) = (key % WORLD_SIZE + dx, key / WORLD_SIZE + dy);
                if x < 0 || y < 0 || x >= WORLD_SIZE || y >= WORLD_SIZE {
                    continue;
                }
                let next = tile_key(x, y);
                if before.contains(&next) && !footprint.contains(&next) && !boundary.contains(&next)
                {
                    boundary.push(next);
                }
            }
        }
        let Some(&start) = boundary.first() else {
            return true;
        };
        let mut reached = vec![start];
        let mut head = 0;
        while head < reached.len() {
            let key = reached[head];
            head += 1;
            for (dx, dy) in DIRECTIONS {
                let (x, y) = (key % WORLD_SIZE + dx, key / WORLD_SIZE + dy);
                let next = tile_key(x, y);
                if x >= 0
                    && y >= 0
                    && x < WORLD_SIZE
                    && y < WORLD_SIZE
                    && x >= min_x
                    && x <= max_x
                    && y >= min_y
                    && y <= max_y
                    && before.contains(&next)
                    && !footprint.contains(&next)
                    && !reached.contains(&next)
                {
                    reached.push(next);
                }
            }
        }
        boundary.iter().all(|k| reached.contains(k))
    }

    fn preserves_access(&self, before: &HashSet<i32>, reach_change: &ReachChange,
        footprint: &[i32], absorbed: &[BuildingIdentity]) -> bool {
        let after = |key: i32| match reach_change {
            ReachChange::Replace(tiles) => tiles.contains(&key),
            ReachChange::Remove => before.contains(&key) && !footprint.contains(&key),
            _ => before.contains(&key),
        };
        if self.units.iter().any(|u| {
            let key = tile_key(u.pos.x.to_num(), u.pos.y.to_num());
            !u.garrisoned
                && !unit_def(u.kind).afloat()
                && !footprint.contains(&key)
                && before.contains(&key)
                && !after(key)
        }) {
            return false;
        }
        for b in self
            .buildings
            .iter()
            .filter(|b| b.owner == self.source.owner && !absorbed.contains(&b.identity))
        {
            let reach =
                BUILD_RANGE + Fx::from_num(building_def(b.kind).footprint) / Fx::from_num(2);
            let radius = reach.ceil().to_num::<i32>();
            let (x, y) = (b.pos.x.to_num::<i32>(), b.pos.y.to_num::<i32>());
            let (mut was, mut stays) = (false, false);
            'approaches: for dy in -radius..=radius {
                for dx in -radius..=radius {
                    if x + dx < 0 || y + dy < 0 || x + dx >= WORLD_SIZE || y + dy >= WORLD_SIZE
                    {
                        continue;
                    }
                    let key = tile_key(x + dx, y + dy);
                    if dist2(
                        b.pos,
                        V2::new(
                            Fx::from_num(x + dx) + crate::fx!("0.5"),
                            Fx::from_num(y + dy) + crate::fx!("0.5"),
                        ),
                    ) > reach * reach
                    {
                        continue;
                    }
                    was |= before.contains(&key);
                    stays |= after(key);
                    if was && stays {
                        break 'approaches;
                    }
                }
            }
            if was && !stays {
                return false;
            }
        }

        true
    }

    pub fn plan(
        &mut self,
        kind: BuildingKind,
        pos: V2,
        facing: u8,
    ) -> Result<PlacementPlan, PlaceError> {
        self.refresh_builder_reach();
        let composes = composes_with_walls(kind);
        let def = building_def(kind);
        let center = footprint_center(def.footprint, pos.x, pos.y);
        let reach = BUILD_RANGE + Fx::from_num(def.footprint) / Fx::from_num(2);
        let pioneer = (kind == BuildingKind::Storehouse).then(|| {
            self.units.iter().find(|u| {
                !u.garrisoned && unit_def(u.kind).builds()
                    && self.walkable(u.pos.x.to_num(), u.pos.y.to_num())
                    && dist2(u.pos, center) <= reach * reach
            }).map(|u| [u.pos])
        }).flatten();
        check_build(
            self.source.seed,
            kind,
            pos.x,
            pos.y,
            |x, y| {
                let k = tile_key(x, y);
                self.foreign_occupied.contains(&k)
                    || (self.occupied.contains(&k) && !(composes && self.wall_keys.contains(&k)))
            },
            |x, y| !self.has_hands || self.builder_reach.contains(&tile_key(x, y)),
            pioneer.as_ref().map(|p| p.as_slice())
                .unwrap_or_else(|| self.frozen_anchors.as_deref().unwrap_or(&self.own)),
            &self.owned_kinds,
            &self.counts,
            &self.stock,
        )?;
        let pos = footprint_center(def.footprint, pos.x, pos.y);
        let footprint: Vec<_> = footprint_tiles(def.footprint, pos.x, pos.y)
            .iter()
            .map(|t| tile_key(t.tx, t.ty))
            .collect();
        let absorbed: Vec<_> = self
            .buildings
            .iter()
            .filter(|b| {
                composes
                    && b.owner == self.source.owner
                    && b.kind == BuildingKind::Wall
                    && footprint.contains(&tile_key(b.pos.x.to_num(), b.pos.y.to_num()))
            })
            .map(|b| b.identity)
            .collect();
        let facing = if kind == BuildingKind::Gatehouse {
            let (x, y) = (pos.x.to_num::<i32>(), pos.y.to_num::<i32>());
            let along_x = self.wall_keys.contains(&tile_key(x - 1, y))
                || self.wall_keys.contains(&tile_key(x + 1, y));
            let along_y = self.wall_keys.contains(&tile_key(x, y - 1))
                || self.wall_keys.contains(&tile_key(x, y + 1));
            match (along_x, along_y) {
                (true, false) => 0,
                (false, true) => 1,
                _ => facing,
            }
        } else if def.requires_water {
            if let Some(berth) = crate::buildings::berth_of(self.source.seed, def.footprint, pos) {
                let (dx, dy) = (berth.x - pos.x, berth.y - pos.y);
                if dx.abs() > dy.abs() {
                    if dx > Fx::ZERO { 1 } else { 3 }
                } else if dy < Fx::ZERO { 2 } else { 0 }
            } else {
                facing
            }
        } else {
            facing
        };
        // Separate components preserve links between depots; their union can hide a new cut.
        let mut access = Vec::new();
        if let Some(keep) = self.keep {
            let before = self.baseline_reach();
            access.push((None, keep, before));
        }
        let margin = TOWN_RADIUS * Fx::from_num(2) + Fx::from_num(def.footprint);
        let depots: Vec<_> = self.buildings.iter()
            .filter(|b| b.owner == self.source.owner && b.kind != BuildingKind::Keep
                && operational(b.state) && building_def(b.kind).accepts != 0
                && (b.pos.x - pos.x).abs() <= margin && (b.pos.y - pos.y).abs() <= margin)
            .map(|b| (b.identity, b.pos)).collect();
        for (identity, anchor) in depots {
            let before = if let Some((_, reach)) = self.depot_reaches.iter().find(|(id,_)| *id == identity) {
                reach.clone()
            } else {
                let reach = Arc::new(keep_reach(anchor, &|x,y| self.walkable(x,y)));
                self.depot_reaches.push((identity, reach.clone()));
                reach
            };
            access.push((Some(identity), anchor, before));
        }
        let mut reach_change = ReachChange::Unchanged;
        let mut depot_changes = Vec::new();
        for (identity, anchor, before) in access {
            let change = if def.passable {
                if absorbed.is_empty() { ReachChange::Unchanged } else { ReachChange::Opened }
            } else if if identity.is_none() { self.collar_preserves(&footprint, &before) }
                else { self.collar_preserves_at(Some(anchor), &footprint, &before) } {
                ReachChange::Remove
            } else {
                ReachChange::Replace(Arc::new(keep_reach(anchor, &|x,y| {
                    self.walkable(x,y) && !footprint.contains(&tile_key(x,y))
                })))
            };
            if !def.passable && !self.preserves_access(&before, &change, &footprint, &absorbed) {
                return Err(PlaceError::NoApproach);
            }
            if let Some(id) = identity { depot_changes.push((id, change)); }
            else { reach_change = change; }
        }
        let mut displaced_units = Vec::new();
        if !def.passable
            && self.units.iter().any(|u| {
                !u.garrisoned
                    && !unit_def(u.kind).afloat()
                    && footprint.contains(&tile_key(u.pos.x.to_num(), u.pos.y.to_num()))
            })
        {
            let exits = keep_reach(pos, &|x, y| {
                self.walkable(x, y) && !footprint.contains(&tile_key(x, y))
            });
            for u in &self.units {
                if u.garrisoned
                    || unit_def(u.kind).afloat()
                    || !footprint.contains(&tile_key(u.pos.x.to_num(), u.pos.y.to_num()))
                {
                    continue;
                }
                let to = nearest_passable_grid(
                    &|x, y| exits.contains(&tile_key(x, y)),
                    u.pos.x,
                    u.pos.y,
                );
                displaced_units.push((u.id, to));
            }
        }
        Ok(PlacementPlan {
            kind,
            pos,
            facing,
            absorbed_walls: absorbed
                .iter()
                .filter_map(|id| match id {
                    BuildingIdentity::Existing(id) => Some(*id),
                    BuildingIdentity::Planned(_) => None,
                })
                .collect(),
            displaced_units,
            footprint,
            absorbed,
            reach_change,
            depot_changes,
            revision: self.revision,
        })
    }

    pub fn accept(&mut self, plan: &PlacementPlan, created_id: Option<u64>) {
        assert_eq!(
            plan.revision, self.revision,
            "placement plan belongs to a different snapshot revision"
        );
        let def = building_def(plan.kind);
        self.stock.pay(&def.cost);
        for b in &self.buildings {
            if plan.absorbed.contains(&b.identity) {
                self.stock.credit(&building_def(b.kind).cost);
            }
        }
        self.buildings
            .retain(|b| !plan.absorbed.contains(&b.identity));
        let identity = created_id
            .map(BuildingIdentity::Existing)
            .unwrap_or_else(|| {
                let identity = BuildingIdentity::Planned(self.next_planned);
                self.next_planned += 1;
                identity
            });
        self.buildings.push(BuildingRow {
            identity,
            owner: self.source.owner,
            kind: plan.kind,
            pos: plan.pos,
            state: if def.build_time > Fx::ZERO {
                BuildState::Site
            } else {
                BuildState::Complete
            },
        });
        for &(id, pos) in &plan.displaced_units {
            if let Some(u) = self.units.iter_mut().find(|u| u.id == id) {
                u.pos = pos;
            }
        }
        let occupied = Arc::make_mut(&mut self.occupied);
        let walk_occupied = Arc::make_mut(&mut self.walk_occupied);
        for key in &plan.footprint {
            occupied.insert(*key);
            if def.passable {
                walk_occupied.remove(key);
            } else {
                walk_occupied.insert(*key);
            }
        }
        self.rebuild_metadata();
        match &plan.reach_change {
            ReachChange::Remove => {
                if let Some(reach) = &mut self.keep_reach {
                    let reach = Arc::make_mut(reach);
                    for key in &plan.footprint {
                        reach.remove(key);
                    }
                }
            }
            ReachChange::Replace(reach) => self.keep_reach = Some(reach.clone()),
            ReachChange::Opened => self.keep_reach = None,
            ReachChange::Unchanged => {}
        }
        for (id, change) in &plan.depot_changes {
            match change {
                ReachChange::Remove => {
                    if let Some((_, reach)) = self.depot_reaches.iter_mut().find(|(key,_)| key == id) {
                        let reach = Arc::make_mut(reach);
                        for key in &plan.footprint { reach.remove(key); }
                    }
                }
                ReachChange::Replace(reach) => {
                    if let Some((_, old)) = self.depot_reaches.iter_mut().find(|(key,_)| key == id) {
                        *old = reach.clone();
                    }
                }
                ReachChange::Opened => self.depot_reaches.retain(|(key,_)| key != id),
                ReachChange::Unchanged => {}
            }
        }
        if self.frozen_anchors.is_none()
            || !plan.displaced_units.is_empty()
            || plan.depot_changes.iter().any(|(_, c)| matches!(c, ReachChange::Replace(_) | ReachChange::Opened))
            || matches!(
                plan.reach_change,
                ReachChange::Replace(_) | ReachChange::Opened
            )
        {
            self.builder_reach_dirty = true;
        } else if !def.passable {
            let reachable = Arc::make_mut(&mut self.builder_reach);
            for key in &plan.footprint {
                reachable.remove(key);
            }
        }
        self.revision += 1;
    }

    pub fn wall_plan(&mut self, tiles: &[(i32, i32)]) -> Vec<Result<PlacementPlan, PlaceError>> {
        self.refresh_builder_reach();
        self.baseline_reach();
        let mut draft = self.clone();
        draft.frozen_anchors = Some(self.own.clone());
        let cost = building_def(BuildingKind::Wall).cost;
        tiles
            .iter()
            .map(|&(x, y)| {
                if !draft.stock.can_afford(&cost) {
                    return Err(PlaceError::CannotAfford);
                }
                let plan = draft.plan(
                    BuildingKind::Wall,
                    V2::new(Fx::from_num(x), Fx::from_num(y)),
                    0,
                )?;
                draft.accept(&plan, None);
                Ok(plan)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32) -> V2 {
        V2::new(
            Fx::from_num(x) + crate::fx!("0.5"),
            Fx::from_num(y) + crate::fx!("0.5"),
        )
    }

    fn town() -> PlacementSnapshot {
        PlacementSnapshot {
            seed: 1,
            owner: 1,
            keep_id: 10,
            stock: Stockpile {
                wood: 9000,
                stone: 9000,
                food: 9000,
                gold: 9000,
            },
            buildings: vec![PlacementBuilding {
                id: 10,
                owner: 1,
                kind: BuildingKind::Keep,
                pos: at(353, 25),
                state: BuildState::Complete,
            }],
            units: vec![],
            nodes: vec![],
        }
    }

    #[test]
    fn a_foundation_can_move_own_hands_but_cannot_cover_someone_elses_unit() {
        for owner in [1, 2] {
            let mut source = town();
            let pos = at(357, 29);
            source.units.push(PlacementUnit { id: 20, owner, kind: UnitKind::Peasant,
                pos, garrisoned: false });
            let result = PlacementContext::new(source).plan(BuildingKind::Tower, pos, 0);
            if owner == 1 {
                assert_eq!(result.unwrap().displaced_units[0].0, 20);
            } else {
                assert_eq!(result.err(), Some(PlaceError::Occupied));
            }
        }
    }

    #[test]
    fn a_wall_cannot_split_two_frontier_depots_off_from_each_other() {
        let seed = crate::compose_seed(7, 3);
        let home = crate::find_keep_site(seed, 0, 2);
        let region = crate::region_at(seed, home.x, home.y);
        let (cx, cy) = (8..WORLD_SIZE-8).flat_map(|y| (8..WORLD_SIZE-8).map(move |x| (x,y)))
            .find(|&(x,y)| crate::region_at(seed, at(x,y).x, at(x,y).y) != region
                && (-6..=6).all(|dx| (-5..=5).all(|dy| crate::is_buildable_tile(seed,x+dx,y+dy))))
            .expect("a buildable courtyard on another island");
        let mut source = town();
        source.seed = seed;
        source.buildings[0].pos = home;
        let mut id = 20;
        for dy in -4i32..=4 { for dx in -5i32..=5 {
            if dx.abs() != 5 && dy.abs() != 4 && !(dx == 0 && dy != 0) { continue; }
            source.buildings.push(PlacementBuilding { id, owner: 1, kind: BuildingKind::Wall,
                pos: at(cx+dx,cy+dy), state: BuildState::Complete });
            id += 1;
        }}
        for dx in [-2,3] {
            source.buildings.push(PlacementBuilding { id, owner: 1, kind: BuildingKind::Storehouse,
                pos: V2::new(Fx::from_num(cx+dx),Fx::from_num(cy)), state: BuildState::Complete });
            id += 1;
            source.units.push(PlacementUnit { id, owner: 1, kind: UnitKind::Peasant,
                pos: at(cx+dx,cy+2), garrisoned: false });
            id += 1;
        }
        for with_hands in [true, false] {
            let mut snapshot = source.clone();
            if !with_hands { snapshot.units.clear(); }
            let mut planner = PlacementContext::new(snapshot);
            assert_eq!(planner.plan(BuildingKind::Wall, at(cx,cy), 0).err(), Some(PlaceError::NoApproach),
                "independent depot floods must preserve the connection, including unstaffed depots");
        }
    }

    #[test]
    fn a_frontier_depot_requires_a_builder_on_the_ground_at_the_plot() {
        let source = town();
        let center = (4..WORLD_SIZE - 4).flat_map(|y| (4..WORLD_SIZE - 4).map(move |x| (x,y)))
            .map(|(x,y)| V2::new(Fx::from_num(x), Fx::from_num(y)))
            .find(|p| dist2(*p, source.buildings[0].pos) > TOWN_RADIUS * TOWN_RADIUS
                && crate::check_place(source.seed, BuildingKind::Storehouse, p.x, p.y,
                    |_,_| false, |_,_| true, &[]).is_ok()).unwrap();
        let hand = PlacementUnit { id: 20, owner: 1, kind: UnitKind::Peasant,
            pos: center, garrisoned: false };
        for variant in 0..5 {
            let mut snapshot = source.clone();
            let mut unit = hand.clone();
            match variant {
                0 => unit.garrisoned = true,
                1 => {
                    unit.owner = 2;
                    unit.pos = V2::new(center.x + crate::fx!("1.5"), center.y + crate::fx!("0.5"));
                }
                2 => unit.kind = UnitKind::Spearman,
                3 => unit.pos = source.buildings[0].pos,
                _ => {}
            }
            if variant < 4 { snapshot.units.push(unit); }
            assert_eq!(PlacementContext::new(snapshot).plan(BuildingKind::Storehouse, center, 0).err(),
                Some(PlaceError::OutsideTown), "invalid pioneer variant {variant}");
        }
        let mut snapshot = source;
        snapshot.units.push(hand);
        let mut planner = PlacementContext::new(snapshot);
        assert!(planner.plan(BuildingKind::Storehouse, center, 0).is_ok());
        assert_eq!(planner.plan(BuildingKind::House, center, 0).err(), Some(PlaceError::OutsideTown));
    }

    #[test]
    fn the_keep_component_is_complete_inside_its_bounded_box() {
        let keep = at(192, 192);
        let footprint = footprint_tiles(building_def(BuildingKind::Keep).footprint, keep.x, keep.y);
        let reach = keep_reach(keep, &|x, y| {
            !footprint.iter().any(|t| t.tx == x && t.ty == y)
        });
        let width = TOWN_RADIUS.ceil().to_num::<usize>() * 4 + 1;
        assert_eq!(reach.len(), width * width - footprint.len());
        assert!(
            reach.len() > 8192,
            "the regression did not cross the old truncation limit"
        );
    }

    #[test]
    fn a_preview_site_cannot_alias_a_real_zero_id_wall() {
        let mut source = town();
        source.buildings.push(PlacementBuilding {
            id: 0,
            owner: 1,
            kind: BuildingKind::Wall,
            pos: at(357, 29),
            state: BuildState::Complete,
        });
        let mut context = PlacementContext::new(source);
        let wall = context.plan(BuildingKind::Wall, at(358, 29), 0).unwrap();
        context.accept(&wall, None);
        let tower = context.plan(BuildingKind::Tower, at(357, 29), 0).unwrap();
        assert_eq!(tower.absorbed_walls, [0]);
        context.accept(&tower, Some(1000));
        assert_eq!(context.counts[BuildingKind::Wall as usize], 1);
        assert_eq!(
            context.plan(BuildingKind::Wall, at(358, 29), 0).err(),
            Some(PlaceError::Occupied)
        );
    }

    #[test]
    fn opening_a_gate_expands_the_component_protected_by_later_plans() {
        let mut source = town();
        source.buildings.extend(
            [
                (356, 28),
                (358, 28),
                (357, 27),
                (357, 29),
                (356, 29),
                (358, 29),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (x, y))| PlacementBuilding {
                id: 20 + i as u64,
                owner: 1,
                kind: BuildingKind::Wall,
                pos: at(x, y),
                state: BuildState::Complete,
            }),
        );
        let man = at(357, 28);
        source.units.push(PlacementUnit {
            id: 30,
            owner: 1,
            kind: UnitKind::Peasant,
            pos: man,
            garrisoned: false,
        });
        let mut context = PlacementContext::new(source);
        assert!(!context.baseline_reach().contains(&tile_key(357, 28)));
        let gate = context
            .plan(BuildingKind::Gatehouse, at(357, 29), 0)
            .unwrap();
        context.accept(&gate, None);
        assert!(
            context.baseline_reach().contains(&tile_key(357, 28)),
            "the open gate did not invalidate the old component"
        );
        assert_eq!(
            context.plan(BuildingKind::Tower, at(357, 30), 0).err(),
            Some(PlaceError::NoApproach)
        );
    }

    #[test]
    fn a_collar_proof_does_not_waive_the_last_worksite_approach() {
        let mut source = town();
        let farm = V2::new(Fx::from_num(357), Fx::from_num(29));
        source.buildings.push(PlacementBuilding {
            id: 40,
            owner: 1,
            kind: BuildingKind::Farm,
            pos: farm,
            state: BuildState::Site,
        });
        let footprint = footprint_tiles(building_def(BuildingKind::Farm).footprint, farm.x, farm.y);
        let reach = BUILD_RANGE
            + Fx::from_num(building_def(BuildingKind::Farm).footprint) / Fx::from_num(2);
        let approach = at(358, 28);
        let mut id = 100;
        for y in 25..=32 {
            for x in 353..=360 {
                let pos = at(x, y);
                if pos == approach
                    || footprint.iter().any(|t| t.tx == x && t.ty == y)
                    || dist2(pos, farm) > reach * reach
                {
                    continue;
                }
                source.buildings.push(PlacementBuilding {
                    id,
                    owner: 1,
                    kind: BuildingKind::Wall,
                    pos,
                    state: BuildState::Complete,
                });
                id += 1;
            }
        }
        let mut context = PlacementContext::new(source);
        let before = context.baseline_reach();
        let laid = [tile_key(358, 28)];
        assert!(before.contains(&laid[0]));
        assert!(context.collar_preserves(&laid, &before));
        assert_eq!(
            context.plan(BuildingKind::Tower, approach, 0).err(),
            Some(PlaceError::NoApproach)
        );
    }
}
