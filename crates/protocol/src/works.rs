use crate::{Building, Gate, GameId, Ladder, Map, Owner, Realm};
use bevy_ecs::prelude::*;
use bevy_platform::collections::HashMap;
use saladin_sim::fortress::{self, Work};
use saladin_sim::structures::Footing;
use saladin_sim::{BuildState, BuildingKind, GameMap, GateStance, Layer, Tile};

/// Nobody's team.
pub const NEUTRAL: u8 = u8::MAX;
/// Most pieces of wall one order raises higher.
const STRETCH: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub id: u64,
    pub owner: u64,
    pub team: u8,
    pub kind: BuildingKind,
    pub state: BuildState,
    pub open: bool,
    pub level: u8,
    pub facing: u8,
    /// Gates only: shut by order, so not even friends may count on it.
    pub barred: bool,
    /// Ground a ladder leaning on this piece stands on.
    pub ladder: Option<Tile>,
    /// Walkway wide enough to carry an engine, which needs three tiles and
    /// stands on the middle one.
    pub broad: bool,
    /// A ditch the water has found.
    pub flooded: bool,
    /// Gates only: the way through, as against the towers beside it.
    pub passage: bool,
}

impl Cell {
    /// What this tile of the finished piece is to those who walk.
    pub fn footing(&self) -> Footing {
        match saladin_sim::structure_def(self.kind).footing {
            Footing::Gate(h) if !self.passage => Footing::Climb(h),
            footing => footing,
        }
    }
}

/// What people have built, tile by tile. Derived from `Building` and `Gate`,
/// never saved, refreshed when either changes.
#[derive(Resource, Default)]
pub struct Works {
    size: i32,
    cells: Vec<Option<Cell>>,
    /// Which cells are taken, in the order they were entered.
    taken: Vec<u32>,
    /// Blueprints block nobody, but a player may not draw over his own.
    plans: HashMap<(u64, Tile), (u64, BuildingKind)>,
    /// Grows with every refresh, so cached routes know when to look again.
    pub version: u32,
}

impl Works {
    pub fn cell(&self, t: Tile) -> Option<&Cell> {
        let inside = t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size;
        self.cells.get(inside.then_some((t.ty * self.size + t.tx) as usize)?)?.as_ref()
    }

    /// Every tile something stands on.
    pub fn taken(&self) -> impl Iterator<Item = (Tile, &Cell)> {
        let size = self.size;
        self.taken.iter().filter_map(move |&i| {
            Some((Tile::new(i as i32 % size, i as i32 / size), self.cells[i as usize].as_ref()?))
        })
    }

    /// The pieces of wall raised higher together with the one at `t`: as far along
    /// as they are joined and equally high, up to the next gate or tower.
    pub fn stretch(&self, t: Tile) -> Vec<u64> {
        let Some(first) = self.cell(t).copied() else { return Vec::new() };
        let alike = |t: Tile| {
            self.cell(t).filter(|c| {
                (c.kind, c.owner, c.level, c.state) == (first.kind, first.owner, first.level, BuildState::Standing)
            })
        };
        let (mut tiles, mut next) = (vec![t], 0);
        while next < tiles.len() && tiles.len() < STRETCH {
            for (dx, dy) in saladin_sim::fortress::STAIR_FOOT {
                let n = tiles[next].step(dx, dy);
                if tiles.len() < STRETCH && alike(n).is_some() && !tiles.contains(&n) {
                    tiles.push(n);
                }
            }
            next += 1;
        }
        tiles.into_iter().filter_map(alike).map(|c| c.id).collect()
    }

    pub fn plan(&self, owner: u64, t: Tile) -> Option<u64> {
        self.plans.get(&(owner, t)).map(|p| p.0)
    }

    /// What this player has drawn on a tile.
    pub fn planned(&self, owner: u64, t: Tile) -> Option<BuildingKind> {
        self.plans.get(&(owner, t)).map(|p| p.1)
    }

    /// Every tile this player has drawn on, in no order.
    pub fn plans_of(&self, owner: u64) -> impl Iterator<Item = Tile> {
        self.plans.keys().filter(move |(whose, _)| *whose == owner).map(|(_, tile)| *tile)
    }

    /// The tile as a mover of `team` meets it. A gate passes its own side
    /// whenever it is not barred, so routes may run through a closed one.
    pub fn met_by(&self, team: u8, t: Tile) -> Option<Work> {
        let c = self.cell(t)?;
        let friendly = c.team == team;
        let footing = match c.state {
            BuildState::Standing if c.flooded => Footing::Solid,
            BuildState::Standing => c.footing(),
            BuildState::Rising | BuildState::Rubble | BuildState::Blueprint => Footing::Open,
        };
        Some(Work { footing, friendly, open: c.open })
    }

    pub fn may_stand(&self, team: u8, t: Tile, layer: Layer, engine: bool) -> bool {
        if engine && layer == Layer::Walkway {
            return self.cell(t).is_some_and(|c| c.broad);
        }
        fortress::may_stand(self.met_by(team, t), layer, engine)
    }

    /// Enter one building, so the next command of the same tick sees it.
    pub fn put(&mut self, id: u64, owner: u64, team: u8, b: &Building, open: bool) {
        if b.state == BuildState::Blueprint {
            self.plans.extend(b.tiles().map(|t| ((owner, t), (id, b.kind))));
            return;
        }
        let great = b.kind == BuildingKind::GreatTower && b.standing();
        let cell = Cell {
            id,
            owner,
            team,
            kind: b.kind,
            state: b.state,
            open,
            level: b.level,
            facing: b.facing,
            barred: false,
            ladder: None,
            broad: great,
            flooded: false,
            passage: false,
        };
        for t in b.tiles() {
            if t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size {
                let i = t.ty * self.size + t.tx;
                let cell = Cell { passage: saladin_sim::placement::is_passage(b.kind, b.at, b.facing, t), ..cell };
                if self.cells[i as usize].replace(cell).is_none() {
                    self.taken.push(i as u32);
                }
            }
        }
    }

    fn cell_mut(&mut self, t: Tile) -> Option<&mut Cell> {
        let inside = t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size;
        self.cells.get_mut(inside.then_some((t.ty * self.size + t.tx) as usize)?)?.as_mut()
    }

    fn set_gate(&mut self, b: &Building, gate: &Gate) {
        for t in b.tiles() {
            if let Some(c) = self.cell_mut(t).filter(|c| c.kind == b.kind) {
                (c.open, c.barred) = (gate.open, gate.stance == GateStance::Shut);
            }
        }
    }

    /// What a tile is depends on its neighbours for two things: how broad a
    /// walkway is, and whether a ditch has met fresh water.
    fn join(&mut self, map: &GameMap) {
        let tile = |i: u32| Tile::new(i as i32 % self.size, i as i32 / self.size);
        let around = |t: Tile| (-1..=1).flat_map(move |y| (-1..=1).map(move |x| t.step(x, y)));
        let top = |t: Tile| {
            self.cell(t).is_some_and(|c| {
                c.state == BuildState::Standing && fortress::height(c.kind, c.level) > 0
            })
        };
        let broad: Vec<Tile> =
            self.taken.iter().map(|&i| tile(i)).filter(|&t| top(t) && around(t).all(top)).collect();
        let sides = |t: Tile| fortress::STAIR_FOOT.map(|(x, y)| t.step(x, y));
        let ditch = |t: Tile| {
            self.cell(t).is_some_and(|c| c.kind == BuildingKind::Ditch && c.state == BuildState::Standing)
        };
        let mut wet: Vec<Tile> = self
            .taken
            .iter()
            .map(|&i| tile(i))
            .filter(|&t| ditch(t) && sides(t).iter().any(|&s| map.is_fresh_water(s)))
            .collect();
        let mut seen: bevy_platform::collections::HashSet<Tile> = wet.iter().copied().collect();
        let mut next = 0;
        while let Some(&t) = wet.get(next) {
            next += 1;
            wet.extend(sides(t).into_iter().filter(|&s| ditch(s) && seen.insert(s)));
        }
        for t in broad {
            self.cell_mut(t).expect("listed above").broad = true;
        }
        for t in wet {
            self.cell_mut(t).expect("listed above").flooded = true;
        }
    }

    pub fn rebuild(world: &mut World) {
        let Some(map) = world.get_resource::<Map>().cloned() else { return };
        let size = map.size();
        let teams: HashMap<u64, u8> =
            world.query::<(&GameId, &Realm)>().iter(world).map(|(id, r)| (id.0, r.team)).collect();
        let mut rows: Vec<_> = world
            .query::<(&GameId, &Owner, &Building, Option<&Gate>, Option<&Ladder>)>()
            .iter(world)
            .map(|(id, o, b, g, l)| (id.0, o.0, *b, g.copied(), l.filter(|l| l.up).map(|l| l.foot)))
            .collect();
        rows.sort_unstable_by_key(|r| r.0);
        let mut works = world.resource_mut::<Works>();
        works.version = works.version.wrapping_add(1);
        if works.size == size {
            let mut taken = std::mem::take(&mut works.taken);
            for i in taken.drain(..) {
                works.cells[i as usize] = None;
            }
            works.taken = taken;
        } else {
            works.size = size;
            works.taken.clear();
            works.cells.clear();
            works.cells.resize((size * size) as usize, None);
        }
        works.plans.clear();
        for (id, owner, b, gate, ladder) in rows {
            works.put(id, owner, teams.get(&owner).copied().unwrap_or(NEUTRAL), &b, false);
            if let Some(gate) = gate {
                works.set_gate(&b, &gate);
            }
            if ladder.is_some()
                && let Some(c) = works.cell_mut(b.at)
            {
                c.ladder = ladder;
            }
        }
        works.join(&map);
    }
}

type Shaped = Or<(Changed<Building>, Changed<Owner>, Changed<Ladder>)>;

/// Rebuild when a piece appeared, changed or fell. A gate that only swung is
/// noted in place.
pub(crate) fn refresh(
    changed: Query<(), (With<Building>, Shaped)>,
    swung: Query<(&Building, &Gate), Changed<Gate>>,
    mut fallen: RemovedComponents<Building>,
    mut thrown: RemovedComponents<Ladder>,
    mut works: ResMut<Works>,
    mut commands: Commands,
) {
    if fallen.read().count() + thrown.read().count() > 0 || !changed.is_empty() {
        commands.queue(Works::rebuild);
        return;
    }
    for (b, gate) in &swung {
        works.set_gate(b, gate);
        works.version = works.version.wrapping_add(1);
    }
}
