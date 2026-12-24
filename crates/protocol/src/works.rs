use crate::{Building, Gate, GameId, Map, Owner, Realm};
use bevy_ecs::prelude::*;
use bevy_platform::collections::HashMap;
use saladin_sim::fortress::{self, Work};
use saladin_sim::structures::Footing;
use saladin_sim::{BuildState, BuildingKind, Layer, Tile};

/// Nobody's team.
pub const NEUTRAL: u8 = u8::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub id: u64,
    pub owner: u64,
    pub team: u8,
    pub kind: BuildingKind,
    pub state: BuildState,
    pub open: bool,
}

/// What people have built, tile by tile. Derived from `Building` and `Gate`,
/// never saved, refreshed when either changes.
#[derive(Resource, Default)]
pub struct Works {
    size: i32,
    cells: Vec<Option<Cell>>,
    /// Which of them hold something.
    filled: Vec<u32>,
    /// Blueprints block nobody, but a player may not draw over his own.
    plans: HashMap<(u64, Tile), u64>,
    /// Grows with every refresh, so cached routes know when to look again.
    pub version: u32,
}

impl Works {
    pub fn cell(&self, t: Tile) -> Option<&Cell> {
        let inside = t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size;
        self.cells.get(inside.then_some((t.ty * self.size + t.tx) as usize)?)?.as_ref()
    }

    pub fn plan(&self, owner: u64, t: Tile) -> Option<u64> {
        self.plans.get(&(owner, t)).copied()
    }

    /// The tile as a mover of `team` meets it. A gate passes its own side
    /// whenever it is not barred, so routes may run through a closed one.
    pub fn met_by(&self, team: u8, t: Tile) -> Option<Work> {
        let c = self.cell(t)?;
        let friendly = c.team == team;
        let footing = match c.state {
            BuildState::Standing => saladin_sim::structure_def(c.kind).footing,
            BuildState::Rising | BuildState::Rubble | BuildState::Blueprint => Footing::Open,
        };
        Some(Work { footing, friendly, open: c.open })
    }

    pub fn may_stand(&self, team: u8, t: Tile, layer: Layer, engine: bool) -> bool {
        fortress::may_stand(self.met_by(team, t), layer, engine)
    }

    /// Enter one building, so the next command of the same tick sees it.
    pub fn put(&mut self, id: u64, owner: u64, team: u8, b: &Building, open: bool) {
        if b.state == BuildState::Blueprint {
            self.plans.extend(b.tiles().map(|t| ((owner, t), id)));
            return;
        }
        let cell = Cell { id, owner, team, kind: b.kind, state: b.state, open };
        for t in b.tiles() {
            if t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size {
                let i = (t.ty * self.size + t.tx) as usize;
                self.cells[i] = Some(cell);
                self.filled.push(i as u32);
            }
        }
    }

    pub fn rebuild(world: &mut World) {
        let size = world.get_resource::<Map>().map_or(0, |m| m.size());
        let teams: HashMap<u64, u8> =
            world.query::<(&GameId, &Realm)>().iter(world).map(|(id, r)| (id.0, r.team)).collect();
        let mut rows: Vec<(u64, u64, Building, bool)> = world
            .query::<(&GameId, &Owner, &Building, Option<&Gate>)>()
            .iter(world)
            .map(|(id, o, b, g)| (id.0, o.0, *b, g.is_some_and(|g| g.open)))
            .collect();
        rows.sort_unstable_by_key(|r| r.0);
        let mut works = world.resource_mut::<Works>();
        works.size = size;
        works.version = works.version.wrapping_add(1);
        if works.cells.len() != (size * size) as usize {
            works.filled.clear();
            works.cells.clear();
            works.cells.resize((size * size) as usize, None);
        }
        for i in std::mem::take(&mut works.filled) {
            works.cells[i as usize] = None;
        }
        works.plans.clear();
        for (id, owner, b, open) in rows {
            works.put(id, owner, teams.get(&owner).copied().unwrap_or(NEUTRAL), &b, open);
        }
    }
}

type Shaped = Or<(Changed<Building>, Changed<Gate>, Changed<Owner>)>;

/// Rebuild when a piece appeared, changed or fell.
pub(crate) fn refresh(
    changed: Query<(), (With<Building>, Shaped)>,
    mut fallen: RemovedComponents<Building>,
    mut commands: Commands,
) {
    if fallen.read().count() > 0 || !changed.is_empty() {
        commands.queue(Works::rebuild);
    }
}
